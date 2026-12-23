// WebKit follows a link in the page, also when the user asks for a new window
// with the middle button or a key. Then, another site would replace the web app.

function wants_new_window(event: MouseEvent, is_macos: boolean): boolean {
    if (event.button === 1) {
        return true;
    }
    const has_command_key = is_macos ? event.metaKey : event.ctrlKey;
    return event.button === 0 && (has_command_key || event.shiftKey);
}

export function watch_new_window_clicks(is_macos: boolean): void {
    const open_new_window = (event: MouseEvent): void => {
        if (
            event.defaultPrevented ||
            !wants_new_window(event, is_macos) ||
            !(event.target instanceof Element)
        ) {
            return;
        }
        const link = event.target.closest<HTMLAnchorElement>("a[href]:not([download])");
        if (link === null || !["http:", "https:"].includes(link.protocol)) {
            return;
        }
        event.preventDefault();
        // The app decides where this opens, as for every new window.
        window.open(link.href, "_blank", "noopener");
    };
    // The web app's own handlers are on the document or below it, so they come
    // first.
    window.addEventListener("click", open_new_window);
    window.addEventListener("auxclick", open_new_window);
}
