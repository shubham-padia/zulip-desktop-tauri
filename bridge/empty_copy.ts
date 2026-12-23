import {is_in_text} from "./text_field.ts";

function is_copy_key(event: KeyboardEvent): boolean {
    if (!event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) {
        return false;
    }
    return (
        event.key.toLowerCase() === "c" ||
        event.key === "Insert" ||
        // The key can have a letter of another script, such as Cyrillic.
        (event.code === "KeyC" && !/^[a-z]$/i.test(event.key))
    );
}

// If nothing is selected, WebKitGTK empties the clipboard when the user copies.
// Other web views do nothing then.
export function keep_clipboard(): void {
    window.addEventListener("keydown", (event) => {
        if (is_copy_key(event) && !is_in_text(event) && window.getSelection()?.type !== "Range") {
            event.preventDefault();
        }
    });
}
