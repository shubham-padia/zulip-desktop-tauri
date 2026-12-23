import {log_failure} from "./background.ts";

// On Linux, a web view doesn't give a page the file of a picture that the user
// drags from the page itself. So this repeats the drop with the file.
export function watch_picture_drags(): void {
    let picture: HTMLImageElement | undefined;
    window.addEventListener("dragstart", ({target}) => {
        picture = target instanceof HTMLImageElement ? target : undefined;
    });
    window.addEventListener("dragend", () => {
        picture = undefined;
    });
    window.addEventListener(
        "drop",
        (event) => {
            const dropped = picture;
            picture = undefined;
            const has_file = event.dataTransfer !== null && event.dataTransfer.files.length > 0;
            // If the web app removed the picture during a drag, nothing told that the
            // drag ended. Then this can be another one.
            if (dropped?.isConnected === true && dropped !== event.target && !has_file) {
                void log_failure(drop_picture(dropped.currentSrc, event));
            }
        },
        {capture: true},
    );
}

async function drop_picture(address: string, event: DragEvent): Promise<void> {
    const {target, clientX, clientY} = event;
    const response = await fetch(address);
    // If the web app doesn't want files here, the web view puts the address into
    // the text.
    if (!response.ok || target === null || !event.defaultPrevented) {
        return;
    }
    const picture = await response.blob();
    const name = new URL(address).pathname.split("/").pop() ?? "";
    const dataTransfer = new DataTransfer();
    dataTransfer.items.add(new File([picture], name, {type: picture.type}));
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
}
