// Waits for a command whose result doesn't matter to the page. It can fail while
// the page is being left. Without this, the web app would report that as an
// error of its own.
export async function log_failure(command: Promise<void>): Promise<void> {
    try {
        await command;
    } catch (error) {
        console.warn("The desktop app refused a command", error);
    }
}
