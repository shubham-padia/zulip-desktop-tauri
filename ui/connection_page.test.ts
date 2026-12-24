// @vitest-environment jsdom
import {afterEach, beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {ConnectionProblem} from "../generated/ConnectionProblem.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {announcement, button, is_turned_off, start_shell, text} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const a = example_organization("a");

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
});

afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
});

function show_problem(problem: ConnectionProblem, delay_ms: number | null = 1000): void {
    const next_attempt = delay_ms === null ? null : Date.now() + delay_ms;
    shell.show(example_snapshot({...a, connection: {type: "failed", problem, next_attempt}}));
}

test("a page that loads has the name of the organization", () => {
    shell.show(example_snapshot({...a, connection: {type: "loading"}}));

    expect(text("main")).toBe("Loading a");
    const label_id = document.querySelector("main")!.getAttribute("aria-labelledby");
    expect(text(`#${label_id}`)).toBe("Loading a");
    // Some screen readers would hide the page, with its button to reload.
    expect(document.querySelector("main")!.ariaBusy).toBeNull();
});

test("a page that is slow to load can be loaded again", () => {
    const snapshot = example_snapshot({...a, connection: {type: "loading"}});
    shell.show(example_snapshot(a));
    shell.show(snapshot);
    vi.advanceTimersByTime(14_000);
    // News about something else doesn't start this from the beginning.
    shell.show(snapshot);
    expect(text("main")).toBe("Loading a");

    vi.advanceTimersByTime(1000);
    expect(text("main [role=status]")).toBe("This is taking longer than usual.");

    const reload = document.querySelector<HTMLElement>("main button")!;
    reload.focus();
    reload.click();
    expect(commands.reload_page).toHaveBeenCalledExactlyOnceWith("id-of-a");
    expect(text("main")).toBe("Loading a");
    expect(document.activeElement).toBe(document.querySelector("main"));

    vi.advanceTimersByTime(15_000);
    expect(text("main [role=status]")).toBe("This is taking longer than usual.");
});

test("each time that an organization loads has its own beginning", () => {
    const snapshot = example_snapshot({...a, connection: {type: "loading"}});
    shell.show(example_snapshot(a));
    shell.show(snapshot);
    vi.advanceTimersByTime(15_000);
    expect(text("main [role=status]")).not.toBe("");
    shell.show(example_snapshot(a));
    shell.show(snapshot);

    expect(text("main")).toBe("Loading a");
});

test("the page to log in is the organization's own", () => {
    shell.show(example_snapshot({...a, connection: {type: "logged_out"}}));

    expect(document.querySelector(".web-area")).not.toBeNull();
});

test.each<[ConnectionProblem, string]>([
    ["unreachable", "Can't connect"],
    [{login_site: {unreachable: {is_retried: true}}}, "Can't open the login page"],
    ["server_error", "Server error"],
    [{invalid_certificate: "expired"}, "Can't connect securely"],
    ["crashed", "Stopped working"],
    ["unresponsive", "Not responding"],
])("the page explains %j", (problem, title) => {
    show_problem(problem);

    expect(text("h1")).toBe(title);
    expect(text(".address")).toBe("a.test");
    // The name can be in a language that goes from right to left.
    expect(text(".page-header b[dir=auto]")).toBe("a");
});

test("the page doesn't suggest a proxy to a user who has one", () => {
    show_problem("unreachable");
    expect(text(".card")).toContain("your network may need a proxy");

    const snapshot = example_snapshot({
        ...a,
        connection: {type: "failed", problem: "unreachable", next_attempt: null},
    });
    const {settings, locked} = snapshot.settings;
    shell.show({
        ...snapshot,
        settings: {settings: {...settings, proxy_mode: "manual"}, locked},
    });
    expect(text(".card")).toContain("your proxy settings may be wrong");
});

test("a new proxy needs a restart before the app can connect", () => {
    const snapshot = {
        ...example_snapshot({
            ...a,
            connection: {type: "failed", problem: "unreachable", next_attempt: null},
        }),
        needs_restart: true,
    };
    shell.show(snapshot);
    expect(text("h1")).toBe("Restart to connect");
    button("Restart Zulip").click();
    expect(commands.restart).toHaveBeenCalledOnce();

    // This server answered, so it isn't about the proxy.
    const {organizations} = example_snapshot({
        ...a,
        connection: {type: "failed", problem: "server_error", next_attempt: null},
    });
    shell.show({...snapshot, organizations});
    expect(text("h1")).toBe("Server error");

    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    shell.show({...snapshot});
    expect(text("h1")).toBe("You're offline");
});

test("the page says what is wrong with a certificate, if the app knows", () => {
    show_problem({invalid_certificate: "expired"});
    expect(text(".card")).toContain("The certificate has expired.");

    show_problem({invalid_certificate: "other"});
    expect(document.querySelector(".card .links")).toBeNull();
});

test("the page explains the problem of another website that people log in on", () => {
    show_problem({login_site: {unreachable: {is_retried: false}}}, null);
    expect(text(".card")).toContain(
        "a uses another website to log in, and that website doesn't answer",
    );
    expect(button("Network settings")).not.toBeNull();
    expect(document.querySelector(".org")!.ariaLabel).toContain("can't connect");

    show_problem({login_site: {invalid_certificate: "expired"}}, null);
    expect(text(".card")).toContain("a uses another website to log in. The certificate");
    expect(text(".card")).toContain("Ask your organization's administrator");
    expect(text(".card .links")).toBe("The certificate has expired.");
    expect(() => button("Network settings")).toThrow();
});

test.each<ConnectionProblem>(["unreachable", "server_error", {invalid_certificate: "expired"}])(
    "without a network, that is the problem, and not %j",
    (problem) => {
        vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);

        show_problem(problem);

        expect(text("h1")).toBe("You're offline");
        // Every organization would have this mark.
        expect(document.querySelector(".org-problem")).toBeNull();
    },
);

test("a page that crashed doesn't need a network to explain that", () => {
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);

    show_problem("crashed");

    expect(text("h1")).toBe("Stopped working");
});

test.each<ConnectionProblem>(["unresponsive", {login_site: {unreachable: {is_retried: false}}}])(
    "the user decides when to reload a page that is %j",
    (problem) => {
        show_problem(problem, null);
        expect(text(".retry")).toBe("");

        const reload = document.querySelector<HTMLButtonElement>("main button")!;
        expect(reload.textContent.trim()).toBe("Reload");
        expect(reload.ariaDisabled).toBeNull();
        reload.click();

        expect(commands.retry_connection).toHaveBeenCalledExactlyOnceWith("id-of-a");
    },
);

test("a site to log in is tried again, and the user can also begin again", () => {
    const problem = {login_site: {unreachable: {is_retried: true}}};
    show_problem(problem, 4000);
    expect(text(".retry")).toBe("Trying again in 4 seconds.");

    show_problem(problem, null);
    expect(text(".retry")).toBe("Connecting…");
    const reload = document.querySelector<HTMLButtonElement>("main button")!;
    expect(reload.textContent.trim()).toBe("Reload");
    reload.click();
    expect(commands.retry_connection).toHaveBeenCalledExactlyOnceWith("id-of-a");
});

test("a screen reader says that the page has a problem", () => {
    shell.show(example_snapshot(a));
    const element = document.querySelector(".pane > [aria-live=polite]");
    expect(announcement()).toBe("");

    // The focus stays in the list, so it doesn't say what is wrong.
    button("Settings").focus();
    show_problem("unreachable");
    expect(announcement()).toBe("Can't connect");
    // It would say nothing about a new element.
    expect(document.querySelector(".pane > [aria-live=polite]")).toBe(element);

    show_problem("no_certificates", null);
    expect(announcement()).toBe("Certificate problem");
    vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
    show_problem("unreachable");
    expect(announcement()).toBe("You're offline");

    shell.show(example_snapshot(a));
    expect(announcement()).toBe("");
});

test("the page counts down to the next attempt", () => {
    show_problem("unreachable", 2000);
    expect(text(".retry")).toBe("Trying again in 2 seconds.");

    vi.advanceTimersByTime(1000);
    expect(text(".retry")).toBe("Trying again in 1 second.");

    show_problem("unreachable", 1500);
    expect(text(".retry")).toBe("Trying again in 2 seconds.");
    show_problem("unreachable", 90_000);
    expect(text(".retry")).toBe("Trying again in 90 seconds.");
    show_problem("unreachable", 91_000);
    expect(text(".retry")).toBe("Trying again in 2 minutes.");
});

test("the page counts down although the clock is set back", () => {
    show_problem("unreachable", 5000);
    const an_hour_ago = Date.now() - 60 * 60 * 1000;
    vi.setSystemTime(an_hour_ago);

    vi.advanceTimersByTime(1000);
    expect(text(".retry")).toBe("Trying again in 4 seconds.");
});

test("a page is slow to load although the clock is set back", () => {
    shell.show(example_snapshot(a));
    shell.show(example_snapshot({...a, connection: {type: "loading"}}));
    const an_hour_ago = Date.now() - 60 * 60 * 1000;
    vi.setSystemTime(an_hour_ago);

    vi.advanceTimersByTime(15_000);
    expect(text("main [role=status]")).toBe("This is taking longer than usual.");
});

test("the user doesn't have to wait for the next attempt", () => {
    show_problem("unreachable");
    button("Try now").focus();
    button("Try now").click();
    expect(commands.retry_connection).toHaveBeenCalledExactlyOnceWith("id-of-a");

    show_problem("unreachable", null);
    expect(text(".retry")).toBe("Connecting…");
    expect(is_turned_off("Try now")).toBe(true);
    expect(document.activeElement).toBe(button("Try now"));
    button("Try now").click();
    expect(commands.retry_connection).toHaveBeenCalledOnce();
});

test("only a problem that a proxy could solve offers the network settings", () => {
    show_problem("unreachable");
    button("Network settings").click();
    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("settings");

    for (const problem of [
        "server_error",
        "crashed",
        "unresponsive",
        {invalid_certificate: "expired"},
    ] as const) {
        show_problem(problem);
        expect(() => button("Network settings"), JSON.stringify(problem)).toThrow();
    }
});

test("with a damaged file of the administrator, the user can only start again", () => {
    show_problem("unusable_enterprise_config");
    expect(text("h1")).toBe("Can't use your administrator's settings");
    expect(text("main p")).toContain("global_config.json is damaged");
    expect(() => button("Network settings")).toThrow();

    button("Restart Zulip").click();
    expect(commands.restart).toHaveBeenCalledOnce();
});

test("without certificates, the user can only start again", () => {
    show_problem("no_certificates");
    expect(text("h1")).toBe("This computer has no certificates");
    expect(text("main p")).toContain("Install the package ca-certificates");
    expect(document.querySelector(".retry")).toBeNull();

    button("Restart Zulip").click();
    expect(commands.restart).toHaveBeenCalledOnce();
});

test("nobody is asked to change a proxy that their administrator chose", () => {
    const snapshot = example_snapshot({
        ...a,
        connection: {type: "failed", problem: "proxy_unsupported", next_attempt: null},
    });
    shell.show(snapshot);
    expect(text("main p")).toContain("Change them");

    shell.show({...snapshot, settings: {...snapshot.settings, locked: ["proxy_mode"]}});
    expect(text("main p")).toBe(
        "This system can't follow what your administrator chose, so Zulip didn't connect.",
    );
});

test("a proxy that the app can't use leads to the network settings", () => {
    const snapshot = example_snapshot({
        ...a,
        connection: {type: "failed", problem: "proxy_unsupported", next_attempt: null},
    });
    shell.show({...snapshot, proxy_problem: "no_usable_server"});
    expect(text("h1")).toBe("Can't use your proxy settings");

    button("Network settings").click();
    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("settings");
    shell.show({...snapshot, view: "settings"});
    expect(text("header h2")).toBe("Network");

    // The new settings don't work either.
    shell.show({...snapshot, proxy_problem: "no_usable_server", needs_restart: true});
    expect(text("h1")).toBe("Can't use your proxy settings");

    // These work, but not for every address.
    shell.show({...snapshot, proxy_problem: "bypass_unsupported", needs_restart: true});
    expect(text("h1")).toBe("Restart to connect");

    shell.show({...snapshot, needs_restart: true});
    expect(text("h1")).toBe("Restart to connect");
    button("Restart Zulip").click();
    expect(commands.restart).toHaveBeenCalledOnce();
});
