// Two things to weigh on the landing page: how little memory Gelabber
// takes, drawn to scale, and how it compares with Discord without Nitro.

import { CheckIcon, CloseIcon } from "../../components/Icons.tsx";
import type { LandingTexts } from "../text.ts";
import { MEMORY, SQUARE_MB } from "./facts.ts";
import { NoteMark } from "./Notes.tsx";

const squares = (mb: number) => Math.ceil(mb / SQUARE_MB);

/** A machine's memory to scale, with what Gelabber takes of it. */
function Machine({
  name,
  parts,
  text,
}: {
  name: "server" | "pc";
  /** `mb` is the number shown, `more` what it adds to the part before. */
  parts: readonly {
    id: "idle" | "call" | "app";
    mb: number;
    more: number;
    note: "server" | "app";
  }[];
  text: LandingTexts;
}) {
  return (
    <figure className={`lp-machine lp-machine-${name}`}>
      <figcaption>{text(`memory.${name}`)}</figcaption>
      <div className="lp-squares" aria-hidden="true">
        {parts.flatMap(({ id, more }) =>
          Array.from({ length: squares(more) }, (_, i) => (
            <i key={`${id}${i}`} className={`lp-square-${id}`} />
          )),
        )}
      </div>
      <dl>
        {parts.map(({ id, mb, note }) => (
          <div key={id} className={`lp-legend-${id}`}>
            <dt>
              {text(`memory.${id}`)}
              <NoteMark id={note} />
            </dt>
            <dd>
              {mb} MB{/* i18n-ok */}
            </dd>
          </div>
        ))}
      </dl>
    </figure>
  );
}

export function Memory({ text }: { text: LandingTexts }) {
  const { idle, call, app } = MEMORY;
  return (
    <section className="lp-memory" data-memory>
      <h2>{text("memory.title", { mb: idle })}</h2>
      <div className="lp-machines">
        <Machine
          name="server"
          parts={[
            { id: "idle", mb: idle, more: idle, note: "server" },
            { id: "call", mb: call, more: call - idle, note: "server" },
          ]}
          text={text}
        />
        <Machine
          name="pc"
          parts={[{ id: "app", mb: app, more: app, note: "app" }]}
          text={text}
        />
      </div>
    </section>
  );
}

const ROWS = [
  { id: "stream", note: "streaming", us: true, them: null },
  { id: "files", note: "files", us: true, them: null },
  { id: "themes", note: "themes", us: true, them: false },
  { id: "code", us: true, them: false },
  { id: "host", us: true, them: false },
  { id: "installer", note: "installer", us: true, them: null },
  { id: "phone", us: false, them: true },
] as const;

/** One side's answer. `who` names the side where the table's head is out of
 * sight (parts.css, narrow windows). */
function Cell({
  who,
  good,
  children,
}: {
  who: string;
  good: boolean | null;
  children: string;
}) {
  return (
    <td data-who={who} data-good={good ?? undefined}>
      {good === true && <CheckIcon />}
      {good === false && <CloseIcon />}
      {children}
    </td>
  );
}

export function Compare({ text }: { text: LandingTexts }) {
  return (
    <section className="lp-compare" id="compare">
      <h2>{text("compare.title")}</h2>
      <table>
        <thead>
          <tr>
            <th scope="col">
              <span className="lp-sr">{text("compare.what")}</span>
            </th>
            <th scope="col">{/* i18n-ok */}Gelabber</th>
            <th scope="col">{text("compare.discord")}</th>
          </tr>
        </thead>
        <tbody>
          {ROWS.map((row) => (
            <tr key={row.id}>
              <th scope="row">
                {text(`compare.${row.id}`)}
                {"note" in row && <NoteMark id={row.note} />}
              </th>
              <Cell who="Gelabber" good={row.us}>
                {text(`compare.${row.id}Us`)}
              </Cell>
              <Cell who={text("compare.discord")} good={row.them}>
                {text(`compare.${row.id}Them`)}
              </Cell>
            </tr>
          ))}
        </tbody>
      </table>
    </section>
  );
}
