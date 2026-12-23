// The web view of an organization is gone for good after `close`. A tab of a
// browser also stays open, unless a script opened it.
//
// This is only for pages that do so by mistake. One that wants to be gone can
// find another way, and only loses its own place.
export function keep_open(): void {
    Object.defineProperty(window, "close", {
        value() {
            // Nothing happens.
        },
        // A page can still use this name for a function of its own.
        configurable: true,
        enumerable: true,
        writable: true,
    });
}
