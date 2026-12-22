// What the user can do from more than one part of the app.

// The app logs why a command failed, and the shell shows it in the state.
export function run(command: Promise<unknown>): void {
    void ignore_failure(command);
}

async function ignore_failure(command: Promise<unknown>): Promise<void> {
    try {
        await command;
    } catch (error) {
        console.error(error);
    }
}
