// Alt shows a hidden menu bar, but not as a part of another shortcut. Many
// people change the layout of their keyboard with Shift and Alt. The app's own
// page uses this too.
export function listen_for_alt(show_menu_bar: (event: Event) => void): void {
    let is_only_alt = false;
    window.addEventListener("keydown", (event) => {
        // A key that the user holds down comes again, also after a click.
        if (!event.repeat) {
            is_only_alt =
                event.key === "Alt" && !event.ctrlKey && !event.metaKey && !event.shiftKey;
        }
    });
    window.addEventListener("pointerdown", () => {
        is_only_alt = false;
    });
    // After Alt+Tab, the page can miss where the user released the key.
    window.addEventListener("blur", () => {
        is_only_alt = false;
    });
    window.addEventListener("keyup", (event) => {
        if (event.key === "Alt" && is_only_alt) {
            show_menu_bar(event);
        }
    });
}
