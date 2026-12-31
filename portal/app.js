// Shows a validator's payouts in the element with id "voterpay".
//
// It only reads public figures from the IceRoot API, in the visitor's own browser. There is no
// server part, no key, no cookie and no tracking. Texts go in with `textContent`, never as HTML.
(() => {
  "use strict";
  const settings = window.VOTERPAY;
  const root = document.getElementById("voterpay");
  if (!settings || !root) return;

  // ---------- the API ----------
  // One request at a time, because the public indexer allows one heavy question per visitor.
  let queue = Promise.resolve();
  const wait = (ms) => new Promise((done) => setTimeout(done, ms));
  async function request(path, fields) {
    for (let attempt = 1; ; attempt++) {
      let response, data;
      try {
        response = await fetch(settings.api + path, {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ network_identifier: { blockchain: "iceroot", network: settings.network }, ...fields }),
          signal: AbortSignal.timeout(20000),
        });
        data = await response.json();
      } catch {
        if (attempt >= 3) throw new Error("offline");
        await wait(800 * attempt);
        continue;
      }
      if (response.ok) return data;
      if (attempt >= 5 || !(data.retriable || response.status === 429)) throw new Error(data.message || "refused");
      await wait(700 * attempt);
    }
  }
  const ask = (path, fields) => (queue = queue.catch(() => {}).then(() => request(path, fields)));
  const payouts = (voter, validator = settings.validator) =>
    ask("/indexer/api/validator/sharing", {
      validator_identifier: { name: validator },
      limit: Math.min(Math.max(settings.periods, 1), 100),
      ...(voter ? { voter } : {}),
    });

  // ---------- numbers and dates ----------
  const UNIT = 10n ** 18n;
  const number = (units) => Number(BigInt(units) / UNIT) + Number(BigInt(units) % UNIT) / 1e18;
  const amount = (value) =>
    value > 0 && value < 0.0001 ? "< 0.0001"
      : value.toLocaleString(undefined, value >= 1 || value === 0 ? { maximumFractionDigits: 2 } : { maximumSignificantDigits: 3 });
  // Rounded down, so that 99.99% never shows as 100%.
  const percent = (value) => `${(Math.floor(value * 100) / 100).toLocaleString()}%`;
  const date = (ms) => new Date(ms).toLocaleDateString(undefined, { day: "numeric", month: "short" });

  // ---------- pieces of the page ----------
  const make = (tag, className, ...children) => {
    const element = document.createElement(tag);
    if (className) element.className = className;
    element.append(...children.filter((child) => child !== null));
    return element;
  };
  const figure = (label, value) => make("div", "vp-card", make("span", "vp-muted", label), make("span", "vp-figure", value));

  function status(interval, owed, paid) {
    if (owed === 0) return ["Nothing owed", ""];
    if (paid >= owed * 0.999999) return ["Paid", "vp-good"];
    if (interval.state !== "closed") return ["Payment expected", ""];
    if (paid >= owed * 0.999) return [`Paid, ${amount(owed - paid)} short`, ""];
    return [paid > 0 ? "Partly paid" : "Not paid", "vp-bad"];
  }
  function table(intervals, voter) {
    const rows = intervals.map((interval) => {
      const part = voter ? interval.voter : interval;
      const [owed, paid] = [number(part.expected), number(part.credited)];
      const [text, className] = status(interval, owed, paid);
      return make("tr", "",
        make("td", "", date(interval.end_ms)), make("td", "", amount(owed)), make("td", "", amount(paid)),
        make("td", className, text));
    });
    const head = ["Ended", "Owed", "Paid", "Status"];
    return make("div", "vp-scroll",
      make("table", "", make("thead", "", make("tr", "", ...head.map((text) => make("th", "", text)))), make("tbody", "", ...rows)));
  }

  // ---------- one voter ----------
  const explorerLink = (validator) => {
    const link = make("a", "", validator);
    link.href = `${settings.explorer}/validator/${encodeURIComponent(validator)}?net=${encodeURIComponent(settings.network)}`;
    return link;
  };
  const received = (data) => data.intervals.filter((i) => i.voter && (i.voter.expected !== "0" || i.voter.credited !== "0"));

  // Everything this voter was owed, by each validator in its vote.
  async function everyValidator(voter, result) {
    const account = await ask("/api/account/details", { account_identifier: { address: voter } });
    const names = (account.vote || []).map((vote) => vote.validator).sort();
    if (!names.length) return void result.replaceChildren(make("p", "", "This address has no vote right now."));
    const rows = [];
    let silent = 0;
    for (const [n, name] of names.entries()) {
      result.replaceChildren(make("p", "vp-muted", `Looking at ${name}, ${n + 1} of ${names.length}…`));
      let mine;
      try {
        mine = received(await payouts(voter, name));
      } catch {
        rows.push(make("tr", "", make("td", "", explorerLink(name)), make("td", "", "?"), make("td", "", "?"), make("td", "", "No answer")));
        continue;
      }
      if (!mine.length) { silent++; continue; }
      const sum = (key) => mine.reduce((total, i) => total + BigInt(i.voter[key]), 0n);
      const [owed, paid] = [number(sum("expected")), number(sum("credited"))];
      const open = mine.some((i) => i.state !== "closed" && BigInt(i.voter.credited) < BigInt(i.voter.expected));
      const [text, className] = status({ state: open ? "settling" : "closed" }, owed, paid);
      rows.push(make("tr", "", make("td", "", explorerLink(name)), make("td", "", amount(owed)), make("td", "", amount(paid)), make("td", className, text)));
    }
    const head = ["Validator", "Owed", "Paid", "Status"];
    result.replaceChildren(...[
      rows.length ? make("div", "vp-scroll", make("table", "",
        make("thead", "", make("tr", "", ...head.map((text) => make("th", "", text)))), make("tbody", "", ...rows))) : null,
      make("p", "vp-muted", `Added up over the last ${settings.periods} periods of each validator you vote for now.${
        silent ? ` ${silent} of them owed you nothing, for example because they don't share.` : ""}`),
    ].filter(Boolean));
  }

  const ERRORS = {
    invalid_request: "This address isn't right. Copy it again from your wallet.",
    offline: "The IceRoot API doesn't answer right now. Try again in a minute.",
  };
  const problem = (error) => ERRORS[error.message] || "Something went wrong. Try again in a minute.";

  function lookup() {
    const input = make("input");
    Object.assign(input, { id: "vp-address", type: "text", autocomplete: "off", spellcheck: false, required: true });
    const label = make("label", "", "Your address");
    label.htmlFor = input.id;
    const button = make("button", "", "Show my payouts");
    const form = make("form", "", label, input, button);
    const result = make("div");
    result.setAttribute("aria-live", "polite");
    form.addEventListener("submit", async (event) => {
      event.preventDefault();
      button.disabled = true;
      result.replaceChildren(make("p", "vp-muted", "Looking it up…"));
      try {
        const voter = input.value.trim().toLowerCase();
        if (!/^t?ice1[02-9ac-hj-np-z]{20,90}$/.test(voter)) throw new Error("invalid_request");
        const mine = received(await payouts(voter));
        result.replaceChildren(mine.length
          ? table(mine, true)
          : make("p", "", "There are no payouts for this address in these periods. Just voted? Your first payout comes after the current period ends."));
        if (settings.allValidators) {
          const more = make("button", "vp-more", "Show all my validators");
          more.type = "button";
          const all = make("div");
          more.addEventListener("click", async () => {
            more.disabled = true;
            await everyValidator(voter, all).catch((error) => all.replaceChildren(make("p", "", problem(error))));
            more.disabled = false;
          });
          result.append(more, all);
        }
      } catch (error) {
        result.replaceChildren(make("p", "", problem(error)));
      } finally {
        button.disabled = false;
      }
    });
    return make("section", "vp-card", make("h3", "", `Check your own payouts, in ${settings.token}`), form, result);
  }

  // ---------- the whole page ----------
  async function show() {
    root.replaceChildren(make("p", "vp-muted", "Loading the payouts…"));
    const data = await payouts();
    const intervals = data.intervals;
    const heading = settings.title ? make("h2", "", settings.title) : null;
    const link = explorerLink(settings.validator);
    if (!intervals.length) {
      root.replaceChildren(...[heading, make("p", "", link, " has no finished payout period yet.")].filter(Boolean));
      return;
    }
    const terms = intervals[0].terms;
    const paid = intervals.reduce((sum, interval) => sum + number(interval.credited), 0);
    root.replaceChildren(...[
      heading,
      make("p", "", link, ` shares ${percent(terms.share_basis_points / 100)} of its rewards with its voters, ${terms.interval_days === 1 ? "every day" : "every week"}.`),
      make("div", "vp-figures",
        figure("Share for voters", percent(terms.share_basis_points / 100)),
        figure(`Paid in the last ${intervals.length} periods`, `${amount(paid)} ${settings.token}`),
        data.summary.closed_intervals ? figure("Paid of all that was owed", percent(data.summary.ratio_ppm / 10000)) : null),
      lookup(),
      make("section", "vp-card", make("h3", "", `Payouts to all voters, in ${settings.token}`), table(intervals, false)),
      make("p", "vp-muted", `Measured by IceRoot's public indexer, at block ${data.block_identifier.index.toLocaleString()}.`),
    ].filter(Boolean));
  }
  show().catch((error) => root.replaceChildren(make("p", "", problem(error))));
})();
