// Whether a key moves the keyboard between the page of an organization and the
// rest of the window. The app's own page uses this too, for the way back.
export function is_area_key(event: KeyboardEvent): boolean {
    return (
        event.key === "F6" && !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey
    );
}
