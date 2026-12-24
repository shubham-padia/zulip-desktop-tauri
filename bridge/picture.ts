import type {PagePicture} from "../generated/PagePicture.ts";

// The app expects exactly this size. See src-tauri/src/notifications/picture.rs.
const SIZE_IN_PIXELS = 96;

// A notification is more useful without its picture than late.
const LONGEST_WAIT_IN_MS = 2000;

// Loads a picture for a notification, with the login and the proxy of the page.
// Returns its pixels, because the system must not read a file that a server
// made. Returns null if there is no picture.
export async function load_picture(icon: string): Promise<PagePicture | null> {
    try {
        const url = new URL(icon, window.location.href);
        const response = await try_to_fetch(url);
        if (response === undefined) {
            return {url: url.href};
        }
        if (!response.ok) {
            return null;
        }
        const pixels = get_pixels(await createImageBitmap(await response.blob()));
        return pixels === null ? null : {pixels};
    } catch (error) {
        console.warn("Could not load the picture of a notification", error);
        return null;
    }
}

// Returns undefined if the page may show the file, but not read it. The app
// has to load it then. This happens if a server keeps its avatars on S3.
async function try_to_fetch(url: URL): Promise<Response | undefined> {
    try {
        return await fetch(url, {signal: AbortSignal.timeout(LONGEST_WAIT_IN_MS)});
    } catch (error) {
        // The browser doesn't tell this from another problem with the network.
        if (error instanceof TypeError && url.origin !== window.location.origin) {
            return undefined;
        }
        throw error;
    }
}

function get_pixels(image: ImageBitmap): number[] | null {
    const canvas = document.createElement("canvas");
    canvas.width = SIZE_IN_PIXELS;
    canvas.height = SIZE_IN_PIXELS;
    const context = canvas.getContext("2d");
    if (context === null) {
        return null;
    }
    context.imageSmoothingQuality = "high";
    context.drawImage(image, 0, 0, SIZE_IN_PIXELS, SIZE_IN_PIXELS);
    return [...context.getImageData(0, 0, SIZE_IN_PIXELS, SIZE_IN_PIXELS).data];
}
