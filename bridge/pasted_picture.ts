import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

// On Linux, a web view doesn't give a page the picture that the user pastes. The
// event is empty then. The app has the picture, so this repeats the event with
// it.
export function watch_pastes(): void {
    document.addEventListener(
        "paste",
        ({clipboardData, target}) => {
            if (clipboardData?.types.length === 0) {
                void log_failure(paste_picture(target ?? document));
            }
        },
        {capture: true},
    );
}

async function paste_picture(target: EventTarget): Promise<void> {
    const picture = await commands.read_pasted_picture();
    if (picture.byteLength === 0) {
        return;
    }
    const clipboardData = new DataTransfer();
    clipboardData.items.add(new File([picture], "image.png", {type: "image/png"}));
    target.dispatchEvent(
        new ClipboardEvent("paste", {clipboardData, bubbles: true, cancelable: true}),
    );
}
