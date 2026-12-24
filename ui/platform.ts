export type Platform = "macos" | "windows" | "linux";

export function get_platform(): Platform {
    const {userAgent} = navigator;
    if (userAgent.includes("Macintosh")) {
        return "macos";
    }
    return userAgent.includes("Windows") ? "windows" : "linux";
}
