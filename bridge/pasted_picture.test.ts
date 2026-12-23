// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import * as commands from "./commands.ts";
import {watch_pastes} from "./pasted_picture.ts";

vi.mock("./commands.ts");

const read_pasted_picture = vi.mocked(commands.read_pasted_picture);

// jsdom has neither of these.
class FakeDataTransfer {
    readonly files: File[] = [];
    readonly items = {
        add: (file: File): void => {
            this.files.push(file);
        },
    };
    get types(): string[] {
        return this.files.length === 0 ? [] : ["Files"];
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
watch_pastes();

const on_paste = vi.fn<(files: File[]) => void>();
document.body.addEventListener("paste", (event) => {
    on_paste([...event.clipboardData!.files]);
});

function paste(...files: File[]): void {
    const clipboardData = new FakeDataTransfer();
    clipboardData.files.push(...files);
    document.body.dispatchEvent(new FakeClipboardEvent("paste", {clipboardData, bubbles: true}));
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
    expect(file).toMatchObject({name: "image.png", type: "image/png", size: 3});
    expect(read_pasted_picture).toHaveBeenCalledTimes(1);
});

test("nothing more happens without a picture", async () => {
    read_pasted_picture.mockResolvedValue(new ArrayBuffer(0));

    paste();
    await Promise.resolve();

    expect(on_paste).toHaveBeenCalledTimes(1);
});

test("the app isn't asked if the web view gives the page a file", () => {
    paste(new File(["x"], "x.png"));

    expect(read_pasted_picture).not.toHaveBeenCalled();
});
