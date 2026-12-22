// Lets a part of the app draw again after a change that is not in the snapshot.

let draw = (): void => undefined;

export function set_draw(new_draw: () => void): void {
    draw = new_draw;
}

export function redraw(): void {
    draw();
}
