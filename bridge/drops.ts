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
    // This is the way that every page can ask for files. For this type, the app
    // answers with those that were dropped, and doesn't ask the user.
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = true;
    input.accept = `application/${key}`;
    input.addEventListener("change", () => {
        const dataTransfer = new DataTransfer();
        const files = input.files ?? [];
        for (const file of files) {
            dataTransfer.items.add(file);
        }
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
    input.click();
}
