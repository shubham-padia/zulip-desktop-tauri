// The app expects exactly this size. See src-tauri/src/notifications/picture.rs.
const SIZE_IN_PIXELS = 96;

// A notification is more useful without its picture than late.
const LONGEST_WAIT_IN_MS = 2000;

// Loads a picture for a notification, with the login and the proxy of the page.
// Returns its pixels, because the system must not read a file that a server
// made. Returns undefined if there is no picture that the page may read.
export async function load_picture(url: string): Promise<Uint8Array | undefined> {
    try {
        const response = await fetch(url, {signal: AbortSignal.timeout(LONGEST_WAIT_IN_MS)});
        if (!response.ok) {
            return undefined;
        }
        return pixels_of(await createImageBitmap(await response.blob()));
    } catch (error) {
        console.warn("Could not load the picture of a notification", error);
        return undefined;
    }
}

function pixels_of(image: ImageBitmap): Uint8Array | undefined {
    const canvas = document.createElement("canvas");
    canvas.width = SIZE_IN_PIXELS;
    canvas.height = SIZE_IN_PIXELS;
    const context = canvas.getContext("2d");
    if (context === null) {
        return undefined;
    }
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, SIZE_IN_PIXELS, SIZE_IN_PIXELS);
    return new Uint8Array(context.getImageData(0, 0, SIZE_IN_PIXELS, SIZE_IN_PIXELS).data);
}
