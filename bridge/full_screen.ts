import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

// A web view tells the app nothing about a video in full screen. This is also
// for one in a frame, such as from YouTube.
export function watch_full_screen(): void {
    document.addEventListener("fullscreenchange", () => {
        const is_full_screen = document.fullscreenElement !== null;
        void log_failure(commands.report_page_event({type: "full_screen", is_full_screen}));
    });
}
