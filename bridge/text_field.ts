// Whether the user edits a text where this happens.
export function is_in_text(event: Event): boolean {
    const [target] = event.composedPath();
    return (
        target instanceof HTMLElement &&
        (target.isContentEditable || target.matches("input, select, textarea"))
    );
}
