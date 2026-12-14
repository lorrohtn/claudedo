// The few calls ClaudeDo makes into whisper.cpp (vendor/whisper.cpp), as
// plain C functions for voice.rs. Everything else of whisper.cpp stays behind
// this file: the Rust side never sees one of its structures.
//
// Nothing here opens the microphone, writes a file or reaches the network.
// The one file that is read is the speech model, at the path that is given.
// whisper.cpp would write what it has to say to the error stream; here it is
// told to say nothing, so no word of what was heard can end up anywhere.

#include "whisper.h"

#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>

extern "C" {

// Asked before every stretch of work: has the user stopped it? Not 0: yes.
typedef int (*cd_voice_asked)(void * who);

}  // extern "C"

namespace {

void say_nothing(enum ggml_log_level, const char *, void *) {}

// Told once, before the first model is read.
void quiet() {
    static std::once_flag once;
    std::call_once(once, [] { whisper_log_set(say_nothing, nullptr); });
}

struct Asked {
    cd_voice_asked ask;
    void * who;
};

bool stop_now(void * data) {
    const Asked * asked = static_cast<const Asked *>(data);
    return asked != nullptr && asked->ask != nullptr && asked->ask(asked->who) != 0;
}

}  // namespace

extern "C" {

// Read the speech model from a file. `path` is UTF-8. Null: it could not be
// read. The model stays in memory until cd_voice_close.
void * cd_voice_open(const char * path) {
    if (path == nullptr) {
        return nullptr;
    }
    try {
        quiet();
        whisper_context_params how = whisper_context_default_params();
        how.use_gpu = false;
        return whisper_init_from_file_with_params(path, how);
    } catch (...) {
        return nullptr;
    }
}

void cd_voice_close(void * model) {
    if (model == nullptr) {
        return;
    }
    try {
        whisper_free(static_cast<whisper_context *>(model));
    } catch (...) {
    }
}

// Turn sound into text. `samples`: one channel, 16000 samples a second, each
// between -1 and 1. `language`: "auto", or a code such as "nl"; a code
// whisper does not know counts as "auto". `ask` may be null. `prompt`: what
// was said just before this sound, so the text runs on from it; null or
// empty for none. `mode` 0: with all care, over thirty seconds of sound.
// 1: a first draft, shown while the user still talks: one guess per word
// instead of five, no second try, a limit to the words, and the model
// listens over the length of the sound only. 2: a part of what was said,
// with care, but listened to over its own length only, which is much faster
// for a short part.
//
// Gives back 0 when it is done: `*text` is then a new UTF-8 string that
// cd_voice_free takes back, and `heard` holds the code of the language the
// text is in. 5: the user stopped it. Anything else: it did not work. In
// both of those cases `*text` is null.
int cd_voice_write(void * model, const float * samples, int count, const char * language, int threads,
                   const char * prompt, int mode,
                   cd_voice_asked ask, void * who, char ** text, char * heard, int heard_size) {
    if (text == nullptr) {
        return 1;
    }
    *text = nullptr;
    if (heard != nullptr && heard_size > 0) {
        heard[0] = 0;
    }
    if (model == nullptr || samples == nullptr || count <= 0) {
        return 1;
    }
    try {
        whisper_context * ctx = static_cast<whisper_context *>(model);
        Asked asked = {ask, who};
        const bool draft = mode == 1;
        whisper_full_params how = whisper_full_default_params(draft ? WHISPER_SAMPLING_GREEDY : WHISPER_SAMPLING_BEAM_SEARCH);
        how.n_threads = threads > 0 ? threads : 4;
        how.translate = false;
        how.no_context = true;
        how.no_timestamps = true;
        how.single_segment = false;
        how.print_special = false;
        how.print_progress = false;
        how.print_realtime = false;
        how.print_timestamps = false;
        how.suppress_blank = true;
        how.suppress_nst = true;
        how.detect_language = false;
        const bool named = language != nullptr && language[0] != 0 && std::strcmp(language, "auto") != 0
            && whisper_lang_id(language) >= 0;
        how.language = named ? language : "auto";
        how.beam_search.beam_size = 5;
        how.greedy.best_of = 5;
        if (prompt != nullptr && prompt[0] != 0) {
            how.initial_prompt = prompt;
        }
        if (mode == 1 || mode == 2) {
            // 50 places a second, with two or three seconds to spare; 1500 is thirty seconds
            const int seconds = count / 16000 + (draft ? 2 : 3);
            const int places = seconds * 50 < 256 ? 256 : seconds * 50;
            how.audio_ctx = places < 1500 ? places : 0;
        }
        if (draft) {
            how.greedy.best_of = 1;
            how.temperature_inc = 0.0f;
            // about three words a second are spoken: far more is whisper repeating itself
            how.max_tokens = (count / 16000 + 1) * 8 + 16;
        }
        how.abort_callback = stop_now;
        how.abort_callback_user_data = &asked;

        if (whisper_full(ctx, how, samples, count) != 0) {
            return stop_now(&asked) ? 5 : 2;
        }
        if (stop_now(&asked)) {
            return 5;
        }

        std::string all;
        const int parts = whisper_full_n_segments(ctx);
        for (int i = 0; i < parts; ++i) {
            const char * part = whisper_full_get_segment_text(ctx, i);
            if (part != nullptr) {
                all += part;
            }
        }
        if (heard != nullptr && heard_size > 0) {
            const char * code = whisper_lang_str(whisper_full_lang_id(ctx));
            std::strncpy(heard, code != nullptr ? code : "", static_cast<size_t>(heard_size) - 1);
            heard[heard_size - 1] = 0;
        }
        char * out = static_cast<char *>(std::malloc(all.size() + 1));
        if (out == nullptr) {
            return 3;
        }
        std::memcpy(out, all.c_str(), all.size() + 1);
        *text = out;
        return 0;
    } catch (...) {
        return 4;
    }
}

void cd_voice_free(char * text) {
    std::free(text);
}

}  // extern "C"
