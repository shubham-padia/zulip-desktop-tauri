// @vitest-environment jsdom
import {afterEach, beforeAll, beforeEach, expect, test, vi} from "vitest";

import type {ServerInfo} from "../generated/ServerInfo.ts";

import * as commands from "./commands.ts";
import {example_organization, example_snapshot} from "./example_state.ts";
import {button, start_shell, text, type_into} from "./test_shell.ts";

vi.mock("./commands.ts");

let shell: Awaited<ReturnType<typeof start_shell>>;

const FIELD = "#organization-url";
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

test("the page is empty when it opens again", () => {
    type_into(FIELD, "b.test");

    shell.show(example_snapshot(a));
    shell.show({...example_snapshot(a), view: "add_organization"});

    expect(field().value).toBe("");
});

test("without organizations, there is nothing to go back to", () => {
    shell.show(example_snapshot());

    expect(text("h1")).toBe("Welcome to Zulip");
    expect(document.querySelector(".header-back")).toBeNull();
    expect(
        [...document.querySelectorAll("main button")].map((each) => each.textContent.trim()),
    ).toEqual(["Connect"]);
});

test("the organization is added", async () => {
    vi.mocked(commands.find_organization).mockResolvedValue(found);
    type_into(FIELD, "b.test");

    await submit();

    expect(commands.find_organization).toHaveBeenCalledExactlyOnceWith("b.test");
    expect(commands.add_organization).toHaveBeenCalledExactlyOnceWith(found);
});

test("Enter does nothing while the app connects", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    await submit();
    await submit();

    expect(commands.find_organization).toHaveBeenCalledOnce();
});

test("the links open in the browser", () => {
    const links = [...document.querySelectorAll<HTMLAnchorElement>("main a")];

    expect(text(".links")).toBe("Find your accounts by email or create an organization");
    expect(links.map(({href}) => href)).toEqual([
        "https://zulipchat.com/accounts/find",
        "https://zulip.com/new/",
    ]);
    // The app opens a new window in the browser.
    expect(links.map(({target}) => target)).toEqual(["_blank", "_blank"]);
});

test("the user can stop while the app connects", async () => {
    answer_late();
    type_into(FIELD, "b.test");
    await submit();
    expect(button("Connecting…").disabled).toBe(true);
    expect(field().disabled).toBe(true);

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
    expect(field().disabled).toBe(false);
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

test("the page says that it failed, and keeps the address", async () => {
    vi.spyOn(console, "error").mockReturnValue();
    vi.mocked(commands.find_organization).mockRejectedValue("invalid_address");
    type_into(FIELD, "b.test");

    await submit();

    expect(text(".field-error")).toBe("Something went wrong. Try again.");
    expect(field().value).toBe("b.test");
    expect(field().getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(field());
});
