// Gets the files that the app has for the page, on Linux, because the user dropped
// or pasted them there. See src-tauri/src/offered_files.rs.
//
// This is the way that every page can ask for files. For this type, the app
// answers with the ones that go with the key, and doesn't ask the user.
export function get_offered_files(key: string, on_files: (files: DataTransfer) => void): void {
    const input = document.createElement("input");
    input.type = "file";
    input.multiple = true;
    input.accept = `application/${key}`;
    input.addEventListener("change", () => {
        const dataTransfer = new DataTransfer();
        const files = input.files ?? [];
        for (const file of files) {
            dataTransfer.items.add(file);
        }
        on_files(dataTransfer);
    });
    input.click();
}
