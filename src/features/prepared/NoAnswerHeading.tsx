/** At most as high as the lowest row, so the list never skips one above it. */
export const NO_ANSWER_HEIGHT = 32;

/** Above the first of the user's own mail that nobody answered. The rows say it
 * themselves to a screen reader: a list box has room for options only. */
export function NoAnswerHeading() {
  return (
    <div className="sift-no-answer" style={{ height: NO_ANSWER_HEIGHT }} aria-hidden>
      No answer yet
    </div>
  );
}
