import {log_failure} from "./background.ts";
import {keep_open} from "./close.ts";
import * as commands from "./commands.ts";
import {replace_dialogs} from "./dialogs.ts";
import {watch_picture_drags} from "./dragged_picture.ts";
import {create_electron_bridge} from "./electron_bridge.ts";
import {keep_clipboard} from "./empty_copy.ts";
import {watch_full_screen} from "./full_screen.ts";
import {watch_history} from "./history.ts";
import {hide_website_navigation} from "./login_page.ts";
import {listen_for_menu_keys} from "./menu_keys.ts";
import {watch_new_window_clicks} from "./new_window.ts";
import {watch_pastes} from "./pasted_picture.ts";
import {replace_print} from "./print.ts";
import {listen_for_shortcuts} from "./shortcuts.ts";
import * as sounds from "./sounds.ts";
import {watch_user} from "./user.ts";

// src-tauri/src/bridge.rs declares this around the script.
declare const page_origin: string;

const is_macos = navigator.userAgent.includes("Macintosh");
const granted = Promise.resolve("granted");

// A site that the user logs in through can do this too.
if (window.top === window) {
    keep_open();
    keep_clipboard();
    if (is_macos) {
        replace_dialogs();
    }
}

// Another site can be in a frame, or in place of the web app during a login.
// The app refuses its commands, so it doesn't need this either.
if (window.top === window && window.location.origin === page_origin) {
    Object.defineProperties(window, {
        electron_bridge: {
            value: Object.freeze(create_electron_bridge()),
        },
        // The web app asks this whether it may notify the user. Here, the app
        // and the system decide that, so the web app may always try.
        Notification: {
            value: Object.freeze({
                permission: "granted",
                requestPermission: async () => await granted,
            }),
        },
    });
    watch_history();
    watch_full_screen();
    hide_website_navigation();
    sounds.watch_sounds();
    watch_user();
    listen_for_shortcuts(is_macos);
    if (navigator.userAgent.includes("Windows")) {
        listen_for_menu_keys(() => {
            void log_failure(commands.report_page_event({type: "shortcut", shortcut: "menu_keys"}));
        });
    } else {
        // WebView2 does these by itself.
        replace_print();
        watch_new_window_clicks(is_macos);
    }
    if (navigator.userAgent.includes("Linux")) {
        watch_pastes();
        watch_picture_drags();
    }
}
