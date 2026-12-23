// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {get_offered_files} from "./offered_files.ts";
import * as pasted_picture from "./pasted_picture.ts";

vi.mock("./commands.ts");
vi.mock("./offered_files.ts");

const offer_pasted_files = vi.mocked(commands.offer_pasted_files);
const read_pasted_picture = vi.mocked(commands.read_pasted_picture);

// jsdom has neither of these.
class FakeDataTransfer {
    readonly files: File[] = [];
    html = "";
    address = "";
    text = "";
    readonly items = {
        add: (file: File): void => {
            this.files.push(file);
        },
    };
    get types(): string[] {
        return [
            ...(this.html === "" ? [] : ["text/html"]),
            ...(this.address === "" ? [] : ["text/uri-list"]),
            ...(this.files.length === 0 ? [] : ["Files"]),
        ];
    }
    getData(type: string): string {
        const data: Record<string, string> = {
            "text/html": this.html,
            "text/uri-list": this.address,
            "text/plain": this.text,
        };
        return data[type] ?? "";
    }
}

class FakeClipboardEvent extends Event {
    readonly clipboardData: FakeDataTransfer;
    constructor(type: string, init: EventInit & {clipboardData: FakeDataTransfer}) {
        super(type, init);
        this.clipboardData = init.clipboardData;
    }
}

vi.stubGlobal("DataTransfer", FakeDataTransfer);
vi.stubGlobal("ClipboardEvent", FakeClipboardEvent);
const exec_command = vi.fn();
vi.stubGlobal("document", Object.assign(document, {execCommand: exec_command}));
pasted_picture.watch_pastes();

const on_paste = vi.fn<(files: File[], event: Event) => void>();
document.body.addEventListener("paste", (event) => {
    on_paste([...event.clipboardData!.files], event);
});

// Returns whether the web view itself still pastes something.
function paste({
    html = "",
    address = "",
    text = "",
    files = [],
}: {html?: string; address?: string; text?: string; files?: File[]} = {}): boolean {
    const clipboardData = new FakeDataTransfer();
    clipboardData.html = html;
    clipboardData.address = address;
    clipboardData.text = text;
    clipboardData.files.push(...files);
    return document.body.dispatchEvent(
        new FakeClipboardEvent("paste", {clipboardData, bubbles: true, cancelable: true}),
    );
}

beforeEach(() => {
    vi.clearAllMocks();
});

test("the page gets a picture that the web view left out", async () => {
    read_pasted_picture.mockResolvedValue(new Uint8Array([1, 2, 3]).buffer);

    paste();

    await vi.waitFor(() => {
        expect(on_paste).toHaveBeenCalledTimes(2);
    });
    const [file] = on_paste.mock.lastCall![0];
    expect(on_paste.mock.lastCall![1]).toMatchObject({bubbles: true, cancelable: true});
    expect(file).toMatchObject({name: "image.png", type: "image/png", size: 3});
    expect(read_pasted_picture).toHaveBeenCalledTimes(1);
});

test("the page gets a picture that comes with HTML from a browser", async () => {
    read_pasted_picture.mockResolvedValue(new Uint8Array([1, 2, 3]).buffer);

    const pastes_html = paste({
        html: '<meta charset="utf-8">\n<img src="https://example.com/a.png">',
    });

    await vi.waitFor(() => {
        expect(on_paste).toHaveBeenCalledOnce();
    });
    expect(on_paste.mock.lastCall![0]).toHaveLength(1);
    expect(exec_command).not.toHaveBeenCalled();
    expect(pastes_html).toBe(false);
});

test("the page gets a picture of the cells of a spreadsheet", async () => {
    read_pasted_picture.mockResolvedValue(new Uint8Array([1, 2, 3]).buffer);
    const cells = "<tbody><tr><td>Name</td></tr></tbody>";

    const pastes_html = paste({
        html: `<table><colgroup width="47"></colgroup>${cells}</table>`,
    });

    await vi.waitFor(() => {
        expect(on_paste).toHaveBeenCalledOnce();
    });
    expect(on_paste.mock.lastCall![0]).toHaveLength(1);
    expect(pastes_html).toBe(false);

    // This is from a website.
    expect(paste({html: `<table><colgroup><col width="47"></colgroup>${cells}</table>`})).toBe(
        true,
    );
});

test("the page gets the address of a picture that the app can't read", async () => {
    read_pasted_picture.mockResolvedValue(new ArrayBuffer(0));

    const address = "https://example.com/a.png";
    paste({html: `<img src="${address}">`, address: `${address}\r\n`});

    await vi.waitFor(() => {
        expect(exec_command).toHaveBeenCalledExactlyOnceWith("insertText", false, address);
    });
    expect(on_paste).not.toHaveBeenCalled();
});

test("the page gets the name of a custom emoji, which has no picture", async () => {
    read_pasted_picture.mockResolvedValue(new ArrayBuffer(0));

    paste({html: '<img alt=":zulip:" class="emoji" src="/emoji.png">', text: ":zulip:"});

    await vi.waitFor(() => {
        expect(exec_command).toHaveBeenCalledExactlyOnceWith("insertText", false, ":zulip:");
    });
});

test("the page gets the files that the user copied in a file manager", async () => {
    offer_pasted_files.mockResolvedValue(true);
    const file = new File(["content"], "file.txt");
    vi.mocked(get_offered_files).mockImplementation((_key, on_files) => {
        const files = new DataTransfer();
        files.items.add(file);
        on_files(files);
    });

    const pastes_path = paste({address: "file:///file.txt"});

    pasted_picture.receive_pasted_files("some-key");

    await offer_pasted_files.mock.results[0]!.value;
    await Promise.resolve();
    expect(on_paste).toHaveBeenCalledTimes(2);
    expect(vi.mocked(get_offered_files).mock.lastCall![0]).toBe("some-key");
    const [files, event] = on_paste.mock.lastCall!;
    expect(files).toEqual([file]);
    expect(event).toMatchObject({target: document.body, bubbles: true, cancelable: true});
    expect(offer_pasted_files).toHaveBeenCalledTimes(1);
    expect(exec_command).not.toHaveBeenCalled();
    expect(pastes_path).toBe(false);
});

test("nothing is pasted if the user doesn't want to upload the files", async () => {
    // The app then sends no message.
    offer_pasted_files.mockResolvedValue(true);

    expect(paste({address: "file:///file.txt"})).toBe(false);
    await offer_pasted_files.mock.results[0]!.value;
    await Promise.resolve();

    expect(on_paste).toHaveBeenCalledOnce();
    expect(exec_command).not.toHaveBeenCalled();
});

test("the page gets an address that isn't of a file", async () => {
    offer_pasted_files.mockResolvedValue(false);

    paste({address: "https://example.com/\r\n"});

    await vi.waitFor(() => {
        expect(exec_command).toHaveBeenCalledExactlyOnceWith(
            "insertText",
            false,
            "https://example.com/",
        );
    });
    expect(get_offered_files).not.toHaveBeenCalled();
});

test.each([
    "<b>Hello</b>",
    '<img src="a.png"> and text',
    '<img src="a.png"><img src="b.png">',
    '<table><colgroup width="47"></colgroup></table><p>text</p>',
])("the web view pastes %s itself", (html) => {
    expect(paste({html})).toBe(true);
    expect(read_pasted_picture).not.toHaveBeenCalled();
});

test("nothing more happens without a picture", async () => {
    read_pasted_picture.mockResolvedValue(new ArrayBuffer(0));

    // Some programs copy text in a way that only the web view knows.
    expect(paste()).toBe(true);
    await read_pasted_picture.mock.results[0]!.value;
    await Promise.resolve();

    expect(on_paste).toHaveBeenCalledTimes(1);
    expect(exec_command).not.toHaveBeenCalled();
});

test("the app isn't asked if the web view gives the page a file", () => {
    paste({files: [new File(["x"], "x.png")], html: '<img src="x.png">'});

    expect(read_pasted_picture).not.toHaveBeenCalled();
});
