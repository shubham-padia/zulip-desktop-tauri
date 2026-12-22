// Tells the app who is logged in, so that people can tell two accounts on one
// server apart. The web app doesn't say that, but its page can ask the server.

import {log_failure} from "./background.ts";
import * as commands from "./commands.ts";

export function watch_user(): void {
    // The web app has more urgent questions for the server while it loads.
    window.addEventListener("load", () => {
        void log_failure(report_user());
    });
}

async function report_user(): Promise<void> {
    const response = await fetch("/json/users/me");
    if (!response.ok) {
        // Nobody is logged in.
        return;
    }
    const answer: unknown = await response.json();
    const user = new Map<string, unknown>(Object.entries(answer ?? {}));
    const full_name = user.get("full_name");
    const email = user.get("email");
    const delivery_email = user.get("delivery_email");
    if (typeof full_name !== "string" || typeof email !== "string") {
        return;
    }
    // The answer has much more, which the app doesn't need.
    await commands.report_page_event({
        type: "user",
        full_name,
        email,
        delivery_email: typeof delivery_email === "string" ? delivery_email : null,
    });
}
