// A clip's or kit pad's offered sounds (Leo 2026-11-30, "do recs" on the sound options page; ../offers.ts): a
// ‹ name › line with the list under it. ‹ › and a click on a row play that sound in place, for you only (st.tryOffer:
// the engine and plug-ins play the project with it in, never saved); Keep puts it in as one Undo step, Back plays
// what was there. Leaving the line (another clip or pad picked) keeps what plays, as the plug-in card's surfing does.
// Plug-in settings an agent offered are on the card's own sound line (Surf.tsx, source Claude).

import { useEffect, useRef } from "react";
import { Button } from "react-aria-components";
import { cx } from "../../ui/kit";
import { Icon } from "../../ui/Icon";
import { noteDecision } from "../agentEdits";
import { offersAt, onAt, placeKey, placeName, useOffer, type OfferPlace } from "../offers";
import { useApp } from "./ctx";

const arrow = "h-5 w-5 grid place-items-center flex-none text-text2 hover:bg-white/6 data-disabled:opacity-40";
const tiny = "h-ctl-xs px-1.5 text-xs leading-none whitespace-nowrap flex-none border-0 rounded-1 bg-ctl text-text data-disabled:opacity-40";

/** The option playing for this person at `place` (tried), else null. */
export function triedAt(st: { tryOffer: { place: OfferPlace; id: string } | null }, place: OfferPlace): string | null {
  return st.tryOffer && placeKey(st.tryOffer.place) === placeKey(place) ? st.tryOffer.id : null;
}

export function OfferLine({ place }: { place: OfferPlace }) {
  const app = useApp();
  const { st, act, model, ui, undo, canEdit } = app;
  const list = offersAt(model, place);
  const on = onAt(model, place);
  const tried = triedAt(st, place);
  const playing = tried ?? on;
  const at = Math.max(0, list.findIndex((x) => x.id === playing));
  const edit = canEdit();

  const tryIt = (id: string | null) => {
    st.tryOffer = id && id !== on ? { place, id, model: null, at: "" } : null;
    act.invalidate(); ui.bump();
  };
  const keep = () => {
    const id = triedAt(st, place);
    const x = list.find((o) => o.id === id);
    if (!id || !x) return;
    st.tryOffer = null;
    undo.step(`Use Sound “${x.name}”`, () => {
      useOffer(model, place, id);
      // The agent's offer was answered (taste learns from it, as from Keep on an edit).
      if (x.by) noteDecision(model.doc, { kind: "keep", by: x.by, what: `offer ${placeName(model, place)}: ${x.name}`, at: Date.now() });
      model.doc.commit();
    });
    act.invalidate(); ui.bump();
  };
  // Picked another clip or pad, or the line went: what plays is kept (a click away keeps it, as surfing does).
  const latest = useRef({ keep, place });
  latest.current = { keep, place };
  useEffect(() => () => { if (triedAt(st, latest.current.place)) latest.current.keep(); }, [placeKey(place)]);

  if (list.length < 2) return null;
  const step = (dir: 1 | -1) => tryIt(list[(at + dir + list.length) % list.length].id);
  const cur = list[at];
  const matched = list.some((x) => x.db !== undefined);
  return (
    <div data-offers={placeKey(place)} className="flex flex-col gap-0.5 text-xs"
      data-info={tried ? "Only you hear this sound. Keep puts it in the project as one Undo step; Back plays what was there."
        : `${list.length} sounds for ${placeName(model, place)}: ‹ and › play the previous and next one in place, for you only${matched ? ", each at the same loudness" : ""}.`}>
      <div className="flex items-center gap-0.5 min-h-5 bg-white/4">
        <Button aria-label="Previous sound" isDisabled={!edit} onPress={() => step(-1)} className={arrow}><Icon name="chevron" className="rotate-90" /></Button>
        <span className={cx("flex-1 min-w-0 flex items-center gap-1 px-1 py-px leading-[13px]", tried && "bg-white/8")}>
          <span className="flex-1 min-w-0 break-words" data-offer-name>{cur.name}</span>
          <span className="flex-none text-text3 tabular-nums" data-offer-count>{at + 1} of {list.length}</span>
        </span>
        <Button aria-label="Next sound" isDisabled={!edit} onPress={() => step(1)} className={arrow}><Icon name="chevron" className="-rotate-90" /></Button>
        {tried && <>
          <Button data-offer-keep onPress={keep} className={tiny} data-info="Keep: this sound goes into the project, for everyone, as one Undo step">Keep</Button>
          <Button data-offer-back onPress={() => tryIt(null)} className={tiny} data-info="Back: what was there plays again; the project didn't change">Back</Button>
        </>}
      </div>
      <div role="listbox" aria-label={`Sounds for ${placeName(model, place)}`} className="flex flex-col border border-line rounded-1">
        {list.map((x, i) => {
          const now = x.id === playing;
          return (
            <button key={x.id} type="button" role="option" aria-selected={now} data-offer={x.id} disabled={!edit}
              onClick={() => tryIt(x.id)}
              className={cx("text-left border-0 border-t border-line first:border-t-0 px-1 py-px leading-[14px] grid grid-cols-[14px_1fr_auto] gap-1",
                now ? (tried ? "bg-accent text-white" : "bg-sel text-text") : "bg-transparent text-text hover:bg-white/6")}>
              <span className="tabular-nums opacity-70">{i + 1}</span>
              <span className="min-w-0 break-words">{x.name}
                {(x.why || x.credit) && <span className="block text-micro opacity-70">{[x.why, x.credit].filter(Boolean).join(" · ")}</span>}
              </span>
              <span className="text-micro tabular-nums opacity-70 text-right">
                {now ? (tried ? "playing" : "kept") : x.id === on ? "kept" : ""}
              </span>
            </button>
          );
        })}
      </div>
      {tried && <span className="text-micro text-orange leading-[13px]">Only you hear this until Keep</span>}
    </div>
  );
}
