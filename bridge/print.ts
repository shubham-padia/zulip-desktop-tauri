import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

// The app prints without margins, and most printers can't reach the edge of
// the paper.
const STYLES = "@page { margin: 1.5cm; }";

// On macOS, a web view ignores `print`. WebKitGTK waits until the page has no open
// request, and the web app always has one, for new messages. Tauri has a
// replacement, but its command can print any page of the app, so this page may not
// use it.
export function replace_print(): void {
    const style_sheet = new CSSStyleSheet();
    style_sheet.replaceSync(STYLES);
    document.adoptedStyleSheets.push(style_sheet);
    Object.defineProperty(window, "print", {
        value() {
            void log_failure(commands.report_page_event({type: "shortcut", shortcut: "print"}));
        },
    });
}
