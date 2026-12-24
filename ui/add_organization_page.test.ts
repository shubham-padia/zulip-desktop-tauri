// @vitest-environment jsdom
import {afterEach, beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {FindOrganizationError} from "../generated/FindOrganizationError.ts";
import type {ServerInfo} from "../generated/ServerInfo.ts";
import type {StateError} from "../generated/StateError.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {announcement, button, start_shell, text, type_into} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const FIELD = "#organization-url";
const DESCRIPTION = "#organization-url-description";
const a = example_organization("a");
const found: ServerInfo = {
    name: "B",
    url: "https://b.test",
    icon_url: null,
    zulip_version: "12.0",
    zulip_feature_level: 400,
};

beforeAll(async () => {
    shell = await start_shell();
});

beforeEach(() => {
    vi.useFakeTimers();
    vi.resetAllMocks();
    shell.show(example_snapshot(a));
    shell.show({...example_snapshot(a), view: "add_organization"});
});

afterEach(() => {
    vi.useRealTimers();
});

function field(): HTMLInputElement {
    return document.querySelector<HTMLInputElement>(FIELD)!;
}

function answer_late(): void {
    vi.mocked(commands.find_organization).mockImplementation(async () => {
        await new Promise((resolve) => {
            setTimeout(resolve, 10_000);
        });
        return found;
    });
}

async function submit(): Promise<void> {
    document.querySelector("form")!.requestSubmit();
    await vi.advanceTimersByTimeAsync(0);
}

test("the field has the focus when the page opens", () => {
    expect(document.activeElement).toBe(field());
});

test("the page greets only a new user", () => {
    expect(text("h1")).toBe("Connect to an organization");
    expect(text(".card")).not.toContain("to get started");
    expect(button("Back to your organization")).toBeDefined();
    expect(field().getAttribute("aria-invalid")).toBeNull();

    shell.show(example_snapshot());
    expect(text("h1")).toBe("Welcome to Zulip");
    expect(text(".card")).toContain("Connect to your organization to get started.");
    expect(() => button("Back to your organization")).toThrow();
});

test("the form doesn't load another page", () => {
    const event = new SubmitEvent("submit", {cancelable: true});
    document.querySelector("form")!.dispatchEvent(event);

    expect(event.defaultPrevented).toBe(true);
});

test("the page is empty when it opens again", () => {
    type_into(FIELD, "b.test");

    shell.show(example_snapshot(a));
    shell.show({...example_snapshot(a), view: "add_organization"});

    expect(field().value).toBe("");
});

test("a look at the settings keeps the address", () => {
    type_into(FIELD, "b.test");

    shell.show({...example_snapshot(a), view: "settings"});
    shell.show({...example_snapshot(a), view: "add_organization"});

    expect(field().value).toBe("b.test");
    expect(document.activeElement).toBe(field());
});

test("the app goes on connecting during a look at the settings", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    await submit();

    shell.show({...example_snapshot(a), view: "settings"});
    await vi.runAllTimersAsync();

    expect(commands.add_organization).toHaveBeenCalledExactlyOnceWith(found, "b.test");
});

test("the app stops connecting when the user opens an organization from the settings", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    await submit();

    shell.show({...example_snapshot(a), view: "settings"});
    shell.show(example_snapshot(a));
    await vi.runAllTimersAsync();

    expect(commands.add_organization).not.toHaveBeenCalled();
});

test("without organizations, there is nothing to go back to", () => {
    shell.show(example_snapshot());

    expect(text("h1")).toBe("Welcome to Zulip");
    expect(document.querySelector(".header-back")).toBeNull();
    expect(
        [...document.querySelectorAll("main button")].map((each) => each.textContent.trim()),
    ).toEqual(["Connect", "Network settings"]);
});

test("the organization is shown when the user stops typing", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);

    type_into(FIELD, "b.te");
    type_into(FIELD, "b.test");
    await vi.runAllTimersAsync();

    expect(commands.find_organization).toHaveBeenCalledExactlyOnceWith("b.test");
    expect(text(DESCRIPTION)).toBe("Bb.test");
    expect(announcement()).toBe("B b.test");
    // The name can be in a language that goes from right to left.
    expect(text(".found-org bdi")).toBe("B");
});

test("a late answer about an old address is ignored", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    await vi.advanceTimersByTimeAsync(1000);
    expect(commands.find_organization).toHaveBeenCalledOnce();

    type_into(FIELD, "");
    await vi.runAllTimersAsync();

    expect(document.querySelector(".found-org")).toBeNull();
});

test("an address that isn't complete is no error while the user types", async () => {
    vi.mocked(commands.find_organization).mockRejectedValue("invalid_address");

    type_into(FIELD, "b.");
    await vi.runAllTimersAsync();

    expect(document.querySelector(".field-error")).toBeNull();
});

test("the organization is added", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    type_into(FIELD, "b.test");

    await submit();

    expect(commands.find_organization).toHaveBeenCalledExactlyOnceWith("b.test");
    expect(commands.add_organization).toHaveBeenCalledExactlyOnceWith(found, "b.test");
});

test("a screen reader says that the app connects", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    expect(announcement()).toBe("");

    await submit();
    expect(announcement()).toBe("Connecting…");
});

test("Enter does nothing while the app connects", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    await submit();
    await submit();

    expect(commands.find_organization).toHaveBeenCalledOnce();
});

test("an address without encryption is shown as such", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue({...found, url: "http://b.test"});
    type_into(FIELD, "b.test");
    await vi.runAllTimersAsync();

    expect(text(".found-org .soft")).toBe("http://b.test");
});

test("the links open in the browser", () => {
    const links = [...document.querySelectorAll<HTMLAnchorElement>("main a")];

    expect(text(".links")).toBe("Find your accounts by email or create an organization");
    expect(links.map(({href}) => href)).toEqual([
        "https://zulipchat.com/accounts/find/",
        "https://zulip.com/new/",
    ]);
    // The app opens a new window in the browser.
    expect(links.map(({target}) => target)).toEqual(["_blank", "_blank"]);
});

test("the user can find their accounts on the server that they typed", async () => {
    const accounts_link = (): string => document.querySelector<HTMLAnchorElement>(".links a")!.href;
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    type_into(FIELD, "b.test");
    await vi.runAllTimersAsync();

    expect(accounts_link()).toBe("https://b.test/accounts/find/");

    type_into(FIELD, "b.tes");

    expect(accounts_link()).toBe("https://zulipchat.com/accounts/find/");
});

test("the server isn't asked twice", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    type_into(FIELD, "b.test");
    await vi.runAllTimersAsync();

    await submit();

    expect(commands.find_organization).toHaveBeenCalledOnce();
    expect(commands.add_organization).toHaveBeenCalledExactlyOnceWith(found, "b.test");
});

test("the user can stop while the app connects", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    field().focus();
    await submit();
    expect(button("Connecting…").disabled).toBe(true);
    expect(field().readOnly).toBe(true);
    // VoiceOver doesn't say an error while the focus comes back to the field.
    expect(document.activeElement).toBe(field());
    expect(field().disabled).toBe(false);

    button("Cancel").click();
    await vi.runAllTimersAsync();

    expect(commands.add_organization).not.toHaveBeenCalled();
    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("organization");
});

test("the app stops connecting when the user opens another organization", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    await submit();

    shell.show(example_snapshot(a));
    await vi.runAllTimersAsync();

    expect(commands.add_organization).not.toHaveBeenCalled();
});

test("a new user can stop too, and keeps the address", async () => {
    shell.show(example_snapshot());
    answer_late();
    type_into(FIELD, "b.test");
    await submit();

    button("Cancel").click();

    expect(field().value).toBe("b.test");
    expect(field().readOnly).toBe(false);
    expect(document.activeElement).toBe(field());
    expect(commands.show_view).not.toHaveBeenCalled();
});

test("an error after the user stopped is ignored", async () => {
    shell.show(example_snapshot());
    vi.mocked(commands.find_organization).mockImplementation(async () => {
        await new Promise((resolve) => {
            setTimeout(resolve, 10_000);
        });
        throw new Error("The server doesn't answer");
    });
    type_into(FIELD, "b.test");
    await submit();
    button("Cancel").click();

    await vi.runAllTimersAsync();

    expect(document.querySelector(".field-error")).toBeNull();
});

test.each<[FindOrganizationError, string]>([
    [
        "proxy_unsupported",
        "Zulip can't use your proxy settings, so it didn't connect. Change them in the network settings.",
    ],
    [
        "unusable_enterprise_config",
        "The file global_config.json is damaged, so Zulip didn't connect. Ask your administrator to repair it, and then restart Zulip.",
    ],
    [
        "no_certificates",
        "This computer has no certificates, so Zulip didn't connect. Install the package ca-certificates, and then restart Zulip.",
    ],
    ["invalid_address", "Enter an address such as your-org.zulipchat.com."],
    [
        {not_found: "https://b.test"},
        "No Zulip organization found at b.test. Check the address and try again.",
    ],
    [
        {server_error: "https://b.test"},
        "b.test has a problem right now. Try again in a few minutes.",
    ],
    [
        {unreachable: "https://b.test"},
        "Can't reach b.test. Check the address and your internet connection, and try again.",
    ],
    [
        {invalid_certificate: "https://b.test"},
        "The certificate for b.test isn't valid, so Zulip didn't connect.",
    ],
])("the page explains %j", async (error, message) => {
    vi.mocked(commands.find_organization).mockRejectedValue(error);
    type_into(FIELD, "b.test");

    await submit();

    expect(text(".field-error")).toBe(message);
    expect(field().getAttribute("aria-invalid")).toBe("true");
    expect(field().getAttribute("aria-describedby")).toBe(DESCRIPTION.slice(1));
    expect(document.activeElement).toBe(field());

    type_into(FIELD, "b.tes");
    expect(document.querySelector(".field-error")).toBeNull();
});

test("nobody is asked to change a proxy that their administrator chose", async () => {
    const snapshot = example_snapshot(a);
    const settings = {...snapshot.settings, locked: ["proxy_mode" as const]};
    shell.show({...snapshot, settings, view: "add_organization"});
    vi.mocked(commands.find_organization).mockRejectedValue("proxy_unsupported");
    type_into(FIELD, "b.test");

    await submit();

    expect(text(".field-error")).toBe(
        "Zulip can't use the proxy that your administrator chose, so it didn't connect.",
    );
});

test("the page has an error if something else goes wrong", async () => {
    const log_error = vi.spyOn(console, "error").mockReturnValue();
    const error = new Error("The window is closing");
    vi.mocked(commands.find_organization).mockRejectedValue(error);
    type_into(FIELD, "b.test");

    await submit();

    expect(text(".field-error")).toBe("Something went wrong. Try again.");
    expect(log_error).toHaveBeenCalledExactlyOnceWith(error);
});

test("a user behind a proxy finds its settings", () => {
    button("Network settings").click();

    expect(commands.show_view).toHaveBeenCalledExactlyOnceWith("settings");
    shell.show({...example_snapshot(a), view: "settings"});
    expect(text("header h2")).toBe("Network");
});

test("the page helps people who type their email address", async () => {
    vi.mocked(commands.find_organization).mockRejectedValue("invalid_address");
    type_into(FIELD, " iago@example.com ");

    await submit();

    expect(text(".field-error")).toBe(
        "This looks like an email address. Enter the address of your organization, or find your accounts by email.",
    );
    const link = document.querySelector<HTMLAnchorElement>(".field-error a")!;
    expect(link.href).toBe("https://zulipchat.com/accounts/find/");
    expect(document.activeElement).toBe(field());

    type_into(FIELD, "https://iago:secret@zulip.example.com");
    await submit();
    expect(text(".field-error")).toBe("Enter an address such as your-org.zulipchat.com.");
});

test.each<[StateError, string]>([
    [
        {already_added: a.organization_id},
        "You're already connected to a. Open it Add another account",
    ],
    [
        {not_saved: {not_allowed: "/config"}},
        "Zulip couldn't save your last change, because it isn't allowed to write to /config.",
    ],
])("the page explains %j when it adds the organization", async (error, message) => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    vi.mocked(commands.add_organization).mockRejectedValue(error);
    type_into(FIELD, "b.test");

    await submit();

    expect(text(".field-error")).toBe(message);
});

test("the page has an error if the organization that was there is gone", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    vi.mocked(commands.add_organization).mockRejectedValue({already_added: "gone"});
    type_into(FIELD, "b.test");

    await submit();

    expect(text(".field-error")).toBe("Something went wrong. Try again.");
});

test("an organization that is already there can be opened", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    vi.mocked(commands.add_organization).mockRejectedValue({already_added: a.organization_id});
    type_into(FIELD, "b.test");
    await submit();

    button("Open it").click();

    expect(commands.activate_organization).toHaveBeenCalledExactlyOnceWith(a.organization_id);
});

test("another account can be added to an organization that is already there", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    vi.mocked(commands.add_organization).mockRejectedValue({already_added: a.organization_id});
    vi.mocked(commands.add_account).mockRejectedValue({not_saved: "failed"});
    type_into(FIELD, "b.test");
    await submit();

    const add = button("Add another account");
    add.click();
    expect(add.isConnected).toBe(false);
    expect(commands.add_account).toHaveBeenCalledExactlyOnceWith(a.organization_id, "b.test");

    await vi.advanceTimersByTimeAsync(0);
    expect(text(".field-error")).toContain("Zulip couldn't save your last change.");
    // The user can try again.
    await submit();
    button("Add another account").click();
    expect(commands.add_account).toHaveBeenCalledTimes(2);
});
