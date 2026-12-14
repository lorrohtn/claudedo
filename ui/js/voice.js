// Talking instead of typing: which language the speech recogniser is told to
// listen for. The recogniser itself is in the program (voice.rs); this page
// never sees the microphone or its sound.

// The hundred languages the recogniser knows, by their codes, as its source
// lists them.
const KNOWN = ('en zh de es ru ko fr ja pt tr pl ca nl ar sv it id hi fi vi he uk el ms cs ro da hu ta no th ur hr bg lt la mi ml cy sk te fa '
  + 'lv bn sr az sl kn et mk br eu is hy ne mn bs kk sq sw gl mr pa si km sn yo so af oc ka be tg sd gu am yi lo uz fo ht ps tk nn mt sa lb my '
  + 'bo tl mg as tt haw ln ha ba jw su yue').split(' ');

// 'auto': the recogniser tells the language by ear.
const AUTO = 'auto';

/** The languages Windows is set to, the one it is shown in first, as far as the recogniser knows them. */
function ofWindows() {
  const tags = navigator.languages?.length ? navigator.languages : [navigator.language];
  const codes = tags.map((tag) => String(tag || '').toLowerCase().split('-')[0]).filter((code) => KNOWN.includes(code));
  return [...new Set(codes)];
}

/** A language by its English name. */
function nameOf(code) {
  if (code === AUTO) return 'Auto';
  try {
    const name = new Intl.DisplayNames(['en'], { type: 'language' }).of(code);
    return name && name !== code ? name : code.toUpperCase();
  } catch {
    return code.toUpperCase();
  }
}

/**
 * The language you talk in, as the recogniser is told: your own pick, or
 * else the language Windows is shown in, or else by ear.
 */
export function spoken(settings) {
  const picked = settings?.voice;
  if (picked === AUTO || KNOWN.includes(picked)) return picked;
  return ofWindows()[0] || AUTO;
}

/** What there is to pick from in the settings: by ear, the languages of Windows, and English. */
export function spokenChoices(settings) {
  const codes = [AUTO, ...ofWindows().slice(0, 3), 'en', spoken(settings)];
  return [...new Set(codes)].map((code) => [code, nameOf(code)]);
}
