// Tells the app whether the user can go back in this page. No system says so for
// a web view in the same way.

import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

function report_history(can_go_back: boolean): void {
    void log_failure(commands.report_page_event({type: "history", can_go_back}));
}

export function watch_history(): void {
    // Not every web view has this yet.
    if ("navigation" in globalThis) {
        const {navigation} = globalThis;
        const report_navigation = (): void => {
            // If the server was down during a reload, WebKitGTK has the page twice in
            // `navigation`. The first page then seems to have one before it.
            report_history(navigation.canGoBack && window.history.length > 1);
        };
        report_navigation();
        navigation.addEventListener("currententrychange", report_navigation);
        return;
    }

    // This stays true after going back to the first page. Going back then does
    // nothing.
    const report_length = (): void => {
        report_history(window.history.length > 1);
    };
    report_length();
    window.addEventListener("hashchange", report_length);
}
