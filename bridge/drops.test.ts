// @vitest-environment jsdom
import {afterEach, expect, test, vi} from "vitest";

import {receive_drop} from "./drops.ts";

// jsdom doesn't have these.
class FakeDataTransfer {
    files: File[] = [];
    items = {
        add: (file: File) => {
            this.files.push(file);
        },
    };
}
class FakeDragEvent extends MouseEvent {
    dataTransfer: FakeDataTransfer | undefined;

    constructor(type: string, init: MouseEventInit & {dataTransfer: FakeDataTransfer}) {
        super(type, init);
        this.dataTransfer = init.dataTransfer;
    }
}
vi.stubGlobal("DataTransfer", FakeDataTransfer);
vi.stubGlobal("DragEvent", FakeDragEvent);

afterEach(() => {
    vi.restoreAllMocks();
});

test("dropped files arrive where the user dropped them", () => {
    const compose_box = document.createElement("textarea");
    document.body.append(compose_box);
    const element_from_point = vi.fn(() => compose_box);
    document.elementFromPoint = element_from_point;
    const file = new File(["content"], "file.txt");
    const asked = vi.fn();
    vi.spyOn(HTMLInputElement.prototype, "click").mockImplementation(function (
        this: HTMLInputElement,
    ) {
        asked({type: this.type, multiple: this.multiple, accept: this.accept});
        Object.defineProperty(this, "files", {value: [file]});
        this.dispatchEvent(new Event("change"));
    });
    const on_drop = vi.fn<(event: Event) => void>();
    document.addEventListener("drop", on_drop);

    receive_drop("some-key", {x: 0.5, y: 0.25});

    expect(asked).toHaveBeenCalledExactlyOnceWith({
        type: "file",
        multiple: true,
        accept: "application/some-key",
    });
    const [x, y] = [window.innerWidth / 2, window.innerHeight / 4];
    expect(element_from_point).toHaveBeenCalledExactlyOnceWith(x, y);
    const [event] = on_drop.mock.lastCall!;
    expect(event).toMatchObject({
        target: compose_box,
        cancelable: true,
        composed: true,
        clientX: x,
        clientY: y,
        dataTransfer: {files: [file]},
    });
});

test("nothing happens if the user dropped the files outside of the page", () => {
    document.elementFromPoint = () => null;
    const click = vi.spyOn(HTMLInputElement.prototype, "click");

    receive_drop("some-key", {x: 1.5, y: 0.25});

    expect(click).not.toHaveBeenCalled();
});
