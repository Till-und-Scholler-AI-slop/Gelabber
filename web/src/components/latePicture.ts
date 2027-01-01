/** Rows of a list that ask for their pictures as it opens: more than fit on
 * a screen, so what is in view never waits. */
const FIRST_ROWS = 30;

/** Whether the picture in this row may wait until it comes near the view
 * (`Avatar`'s `lazy`). For lists that draw every row, however long. */
export const latePicture = (index: number): boolean => index >= FIRST_ROWS;
