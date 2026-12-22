import {expect, test} from "vitest";

import {included_ids, license_document} from "./licenses.ts";

const used = [{kind: null}];

test("only the packages in the program count", () => {
    const ids = included_ids({
        workspace_members: ["app", "core"],
        resolve: {
            nodes: [
                {
                    id: "app",
                    deps: [
                        {pkg: "core", dep_kinds: used},
                        {pkg: "window", dep_kinds: [{kind: "build"}, {kind: null}]},
                        {pkg: "test-tool", dep_kinds: [{kind: "dev"}]},
                        {pkg: "build-tool", dep_kinds: [{kind: "build"}]},
                    ],
                },
                {id: "core", deps: [{pkg: "json", dep_kinds: used}]},
                {id: "window", deps: [{pkg: "drawing", dep_kinds: used}]},
                {id: "test-tool", deps: [{pkg: "random", dep_kinds: used}]},
            ],
        },
    });

    expect(ids).toEqual(new Set(["window", "json", "drawing"]));
});

test("a text that packages share appears once", () => {
    const document = license_document([
        {name: "window 2.0.0", license: "MIT", url: "https://a.test", texts: ["Text of MIT"]},
        {name: "json 1.0.0", license: "MIT", url: "https://b.test", texts: ["Text of MIT", "More"]},
    ]);

    expect(document.split("Text of MIT")).toHaveLength(2);
    expect(document).toContain("json 1.0.0\nwindow 2.0.0\n");
    expect(document).toContain("\n\nMore\n");
});

test("a package without a text says where its license is", () => {
    const document = license_document([
        {name: "json 1.0.0", license: "MIT", url: "https://b.test", texts: []},
    ]);

    expect(document).toContain("json 1.0.0\n");
    expect(document).toContain("License: MIT\nhttps://b.test\n");
});
