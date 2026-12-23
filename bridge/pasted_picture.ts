import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";
import {get_offered_files} from "./offered_files.ts";

// Where the user pasted files last.
let files_target: EventTarget | undefined;

// On Linux, a web view doesn't give a page the picture or the files that the user
// pastes. The app has them, so this repeats the event with them.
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
            } else if (is_list_of_files(clipboardData.types)) {
                // The web view would paste where the files are.
                event.preventDefault();
                const text =
                    clipboardData.getData("text/plain") ||
                    clipboardData.getData("text/uri-list").trim();
                void log_failure(paste_files(target ?? document, text));
            } else if (is_shown_by_picture(clipboardData.getData("text/html"))) {
                // The web view would paste the text that comes with the picture. The
                // user only wants that if there is no picture. For a custom emoji, it
                // is the name, such as ":zulip:".
                event.preventDefault();
                event.stopImmediatePropagation();
                const text =
                    clipboardData.getData("text/uri-list").trim() ||
                    clipboardData.getData("text/plain");
                void log_failure(paste_picture(target ?? document, text));
            }
        },
        {capture: true},
    );
}

// Whether the web app expects a picture together with this. It has a function for
// that, but the web view leaves out the picture.
function is_shown_by_picture(html: string): boolean {
    const {body} = new DOMParser().parseFromString(html, "text/html");
    return is_single_image(body) || is_from_libreoffice_calc(body);
}

// A browser copies a picture together with HTML that shows it.
function is_single_image(body: HTMLElement): boolean {
    return body.querySelectorAll("img").length === 1 && body.textContent.trim() === "";
}

// The web view also leaves out the name of the program, which the web app looks
// for. Other programs have the width of a column in a "col" element.
function is_from_libreoffice_calc(body: HTMLElement): boolean {
    return (
        body.children.length === 1 &&
        body.querySelector(":scope > table > colgroup[width]") !== null
    );
}

// The web view leaves out the text that comes with files. A copied link has other
// types too.
function is_list_of_files(types: readonly string[]): boolean {
    return types.length === 1 && types[0] === "text/uri-list";
}

async function paste_files(target: EventTarget, text: string): Promise<void> {
    files_target = target;
    if (!(await commands.offer_pasted_files())) {
        insert_text(text);
    }
}

export function receive_pasted_files(key: string): void {
    const target = files_target ?? document;
    get_offered_files(key, (files) => {
        repeat_paste(target, files);
    });
}

async function paste_picture(target: EventTarget, text = ""): Promise<void> {
    const picture = await commands.read_pasted_picture();
    if (picture.byteLength === 0) {
        insert_text(text);
        return;
    }
    const clipboardData = new DataTransfer();
    clipboardData.items.add(new File([picture], "image.png", {type: "image/png"}));
    repeat_paste(target, clipboardData);
}

function insert_text(text: string): void {
    if (text !== "") {
        // eslint-disable-next-line @typescript-eslint/no-deprecated -- Unlike other ways, the user can undo this.
        document.execCommand("insertText", false, text);
    }
}

function repeat_paste(target: EventTarget, clipboardData: DataTransfer): void {
    target.dispatchEvent(
        new ClipboardEvent("paste", {clipboardData, bubbles: true, cancelable: true}),
    );
}
