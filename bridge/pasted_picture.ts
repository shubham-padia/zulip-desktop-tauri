import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

// On Linux, a web view doesn't give a page the picture that the user pastes. The
// app has the picture, so this repeats the event with it.
export function watch_pastes(): void {
    document.addEventListener(
        "paste",
        (event) => {
            const {clipboardData, target} = event;
            if (clipboardData === null || clipboardData.files.length > 0) {
                return;
            }
            if (clipboardData.types.length === 0) {
                void log_failure(paste_picture(target ?? document));
            } else if (is_single_image(clipboardData.getData("text/html"))) {
                // The web view would paste the text that comes with the picture. The
                // user only wants that if there is no picture. For a custom emoji, it
                // is the name, such as ":zulip:".
                event.preventDefault();
                const text =
                    clipboardData.getData("text/uri-list").trim() ||
                    clipboardData.getData("text/plain");
                void log_failure(paste_picture(target ?? document, text));
            }
        },
        {capture: true},
    );
}

// A browser copies a picture together with HTML that shows it. The web app has a
// function with the same name for this, and then expects a file.
function is_single_image(html: string): boolean {
    const {body} = new DOMParser().parseFromString(html, "text/html");
    return body.querySelectorAll("img").length === 1 && body.textContent.trim() === "";
}

async function paste_picture(target: EventTarget, text = ""): Promise<void> {
    const picture = await commands.read_pasted_picture();
    if (picture.byteLength === 0) {
        if (text !== "") {
            // eslint-disable-next-line @typescript-eslint/no-deprecated -- Unlike other ways, the user can undo this.
            document.execCommand("insertText", false, text);
        }
        return;
    }
    const clipboardData = new DataTransfer();
    clipboardData.items.add(new File([picture], "image.png", {type: "image/png"}));
    target.dispatchEvent(
        new ClipboardEvent("paste", {clipboardData, bubbles: true, cancelable: true}),
    );
}
