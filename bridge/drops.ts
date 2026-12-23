import {get_offered_files} from "./offered_files.ts";

// Gets the files that the user dropped on the page, on Linux. WebKitGTK gives a
// page no dropped files since version 2.50, so the app tells the page about the
// drop. See src-tauri/src/drops.rs.
//
// The place is a part of the page's width and height. The app has another idea
// of a pixel if the page is zoomed.
export function receive_drop(key: string, place: {x: number; y: number}): void {
    const clientX = place.x * window.innerWidth;
    const clientY = place.y * window.innerHeight;
    const target = document.elementFromPoint(clientX, clientY);
    if (target === null) {
        return;
    }
    get_offered_files(key, (dataTransfer) => {
        target.dispatchEvent(
            new DragEvent("drop", {
                bubbles: true,
                cancelable: true,
                composed: true,
                clientX,
                clientY,
                dataTransfer,
            }),
        );
    });
}
