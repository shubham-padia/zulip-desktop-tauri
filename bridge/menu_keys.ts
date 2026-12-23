// The numbers of keys on Windows. The ones of letters and digits are their
// characters.
const TAB = 9;
const LEFT = 37;
const RIGHT = 39;
const F11 = 122;
const PLUS = 187;
const COMMA = 188;
const MINUS = 189;

// The user holds these down to zoom further.
const REPEATED_KEYS = new Set([PLUS, MINUS]);

const CONTROL_KEYS = [TAB, PLUS, COMMA, MINUS, ...get_character_codes("0123456789MRW")];
const CONTROL_SHIFT_KEYS = [TAB, ...get_character_codes("CKMNRS")];

function get_character_codes(characters: string): number[] {
    return Array.from(characters, (character) => character.codePointAt(0) ?? 0);
}

function get_keys_of_menu({altKey, ctrlKey, metaKey, shiftKey}: KeyboardEvent): number[] {
    if (metaKey) {
        return [];
    }
    if (altKey) {
        return ctrlKey || shiftKey ? [] : [LEFT, RIGHT];
    }
    if (ctrlKey) {
        return shiftKey ? CONTROL_SHIFT_KEYS : CONTROL_KEYS;
    }
    return shiftKey ? [] : [F11];
}

// On Windows, a web view that has the keyboard doesn't pass on the shortcuts of
// the menu. So each page tells the app about them. The app itself checks which
// keys are down: see `command_for_keys` in src-tauri/src/menu.rs. The shortcuts
// that only the menu has are to quit, and to open the developer tools.
export function listen_for_menu_keys(follow_menu_keys: () => void): void {
    window.addEventListener("keydown", (event) => {
        // The menu knows a key by its number, which is the same in every
        // keyboard layout. Only this has it.
        // eslint-disable-next-line @typescript-eslint/no-deprecated, unicorn/prefer-keyboard-event-key
        const key = event.keyCode;
        if (event.defaultPrevented || !get_keys_of_menu(event).includes(key)) {
            return;
        }
        event.preventDefault();
        if (!event.repeat || REPEATED_KEYS.has(key)) {
            follow_menu_keys();
        }
    });
}
