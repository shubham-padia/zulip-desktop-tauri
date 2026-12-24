// @vitest-environment jsdom
import {beforeEach, expect, test, vi} from "vitest";

import {watch_picture_drags} from "./dragged_picture.ts";

// jsdom has neither of these.
class FakeDataTransfer {
    readonly files: File[] = [];
    readonly items = {
        add: (file: File): void => {
            this.files.push(file);
        },
    };
}

class FakeDragEvent extends MouseEvent {
    readonly dataTransfer: FakeDataTransfer;
    constructor(type: string, init: MouseEventInit & {dataTransfer: FakeDataTransfer}) {
        super(type, init);
        this.dataTransfer = init.dataTransfer;
    }
}

vi.stubGlobal("DataTransfer", FakeDataTransfer);
vi.stubGlobal("DragEvent", FakeDragEvent);
const fetch = vi.fn<(address: string) => Promise<Response>>();
vi.stubGlobal("fetch", fetch);
// jsdom can't put a blob of Node into a file.
const read = vi.fn<() => Promise<Blob>>();
watch_picture_drags();

document.body.innerHTML = '<img /><p>text</p><div id="compose"></div><textarea></textarea>';
const picture = document.querySelector("img")!;
Object.defineProperty(picture, "currentSrc", {value: "https://zulip.example.com/a/cat.png?b=c"});
const compose = document.querySelector<HTMLElement>("#compose")!;
const on_drop = vi.fn<(files: File[], place: {x: number; y: number}) => void>();
compose.addEventListener("drop", (event) => {
    event.preventDefault();
    event.stopPropagation();
    on_drop([...event.dataTransfer!.files], {x: event.clientX, y: event.clientY});
});

function drag(from: Element, to: Element, files: File[] = []): void {
    const dataTransfer = new FakeDataTransfer();
    dataTransfer.files.push(...files);
    const init = {bubbles: true, cancelable: true, dataTransfer, clientX: 20, clientY: 30};
    from.dispatchEvent(new FakeDragEvent("dragstart", init));
    to.dispatchEvent(new FakeDragEvent("drop", init));
    from.dispatchEvent(new FakeDragEvent("dragend", init));
}

beforeEach(() => {
    vi.clearAllMocks();
    read.mockResolvedValue(new Blob(["abc"], {type: "image/png"}));
    fetch.mockResolvedValue(Object.assign(new Response(), {blob: read}));
});

test("the page gets the file of its own picture", async () => {
    drag(picture, compose);

    await vi.waitFor(() => {
        expect(on_drop).toHaveBeenCalledTimes(2);
    });
    expect(on_drop.mock.lastCall![0]).toMatchObject([
        {name: "cat.png", type: "image/png", size: 3},
    ]);
    expect(on_drop.mock.lastCall![1]).toEqual({x: 20, y: 30});
    expect(fetch).toHaveBeenCalledExactlyOnceWith("https://zulip.example.com/a/cat.png?b=c");
});

test("a text field that takes no files keeps the address", async () => {
    drag(picture, document.querySelector("textarea")!);
    await fetch.mock.results[0]!.value;
    await Promise.resolve();

    expect(read).not.toHaveBeenCalled();
});

test("the page doesn't get the error of the server as a picture", async () => {
    const response = Object.assign(new Response("", {status: 403}), {blob: read});
    fetch.mockResolvedValue(response);

    drag(picture, compose);
    await fetch.mock.results[0]!.value;
    await Promise.resolve();

    expect(read).not.toHaveBeenCalled();
});

test("a later drop gets no picture from an earlier drag", () => {
    const drop = (): void => {
        const init = {bubbles: true, cancelable: true, dataTransfer: new FakeDataTransfer()};
        compose.dispatchEvent(new FakeDragEvent("drop", init));
    };
    const start = (): void => {
        const init = {bubbles: true, dataTransfer: new FakeDataTransfer()};
        picture.dispatchEvent(new FakeDragEvent("dragstart", init));
    };

    // The web view doesn't tell the page about the end of either drag.
    start();
    drop();
    drop();
    expect(fetch).toHaveBeenCalledOnce();

    start();
    picture.remove();
    drop();
    expect(fetch).toHaveBeenCalledOnce();
    document.body.prepend(picture);
});

test("nothing is loaded for other drags", () => {
    drag(document.querySelector("p")!, compose);
    drag(picture, picture);
    drag(picture, compose, [new File(["x"], "x.png")]);
    // This one comes from another program.
    compose.dispatchEvent(
        new FakeDragEvent("drop", {dataTransfer: new FakeDataTransfer(), cancelable: true}),
    );

    expect(fetch).not.toHaveBeenCalled();
});
