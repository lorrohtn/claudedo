// The one door between the window and the program behind it. Inside the app
// that program is the Rust side; in a browser it is a stand-in with made-up data.

const tauri = window.__TAURI__;

export const preview = !tauri;

const door = tauri
  ? {
      call: (name, args) => tauri.core.invoke(name, args),
      on: (handler) => { tauri.event.listen('claudedo://event', (event) => handler(event.payload)); },
    }
  : (await import('./preview.js')).createPreview();

/** Ask the program to do something. Rejects with a plain sentence when it cannot. */
export const call = door.call;

/**
 * Hear what the program reports:
 *   { type: 'state', state: 'idle' | 'running' | 'locked', step, chatId }
 *   { type: 'item', chatId, index, item }     a line was added to a chat
 *   { type: 'step', chatId, index, ok }       the step at that place ended: it went well, or it failed
 *   { type: 'chats' }                         the list of chats changed
 *   { type: 'engine' }                        Claude Code's sign-in window closed: read Claude's side again
 *   { type: 'shown' } / { type: 'hidden' }    the window came up / went away
 *   { type: 'mic' }                           the microphone key was pressed: start or end talking
 */
export const on = door.on;
