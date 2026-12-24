type DialogType = "alert" | "confirm";

// On macOS, a web view ignores `alert` and `confirm`. The page has to wait for
// the answer, so this can't be a command. See src-tauri/src/page_dialogs.rs.
export function replace_dialogs(): void {
    Object.defineProperties(window, {
        alert: {
            value(text: unknown = "") {
                ask_user("alert", text);
            },
        },
        confirm: {
            value: (text: unknown = "") => ask_user("confirm", text),
        },
    });
}

function ask_user(type: DialogType, text: unknown): boolean {
    const request = new XMLHttpRequest();
    try {
        request.open("POST", "zulip-dialog://localhost/", false);
        request.send(JSON.stringify({type, text: String(text)}));
    } catch {
        // A site can forbid all requests to others.
        return false;
    }
    return request.responseText === "true";
}
