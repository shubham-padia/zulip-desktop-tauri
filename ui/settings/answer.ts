import {redraw} from "../redraw.ts";

// Remembers what a command answered, for a page that shows it. Draws the page
// again once there is an answer.
export class Answer<Result> {
    #key: string | undefined;
    #is_asked = false;
    #question = 0;
    #result: Result | undefined;
    readonly #ask: () => Promise<Result>;

    constructor(ask: () => Promise<Result>) {
        this.#ask = ask;
    }

    // Asks again when the key changes. There is no result until the answer.
    get(key: string): Result | undefined {
        if (key !== this.#key) {
            this.#key = key;
            this.#result = undefined;
            this.#is_asked = false;
        }
        if (!this.#is_asked) {
            this.#is_asked = true;
            void this.#update();
        }
        return this.#result;
    }

    // For a change that the key doesn't tell. The last result stays until the
    // new answer.
    ask_again(): void {
        this.#is_asked = false;
        redraw();
    }

    async #update(): Promise<void> {
        this.#question += 1;
        const question = this.#question;
        try {
            const result = await this.#ask();
            if (question === this.#question) {
                this.#result = result;
                redraw();
            }
        } catch (error) {
            console.error(error);
            if (question === this.#question) {
                this.#result = undefined;
                // The next time that the page is drawn asks again.
                this.#is_asked = false;
            }
        }
    }
}
