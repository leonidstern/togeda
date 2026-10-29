/** A page that can't open (a link that ended or is off): one line on what to do. */
export function Ended({ text }: { text: string }) {
  return (
    <div className="h-full grid place-items-center bg-lane text-text px-6">
      <div className="max-w-[420px] flex flex-col gap-3 text-center">
        <b className="font-medium text-title">Togeda</b>
        <p id="review-ended" className="m-0 text-text2 leading-[1.4]">{text}</p>
      </div>
    </div>
  );
}
