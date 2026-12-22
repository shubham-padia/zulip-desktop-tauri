import {create_electron_bridge} from "./electron_bridge.ts";

// src-tauri/src/bridge.rs declares this around the script.
declare const page_origin: string;

// Another site can be in a frame, or in place of the web app during a login.
// The app refuses its commands, so it doesn't need this either.
if (window.top === window && window.location.origin === page_origin) {
    Object.defineProperty(window, "electron_bridge", {
        value: Object.freeze(create_electron_bridge()),
    });
}
