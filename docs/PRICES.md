# Current prices, in pictures

Screenshots of the price estimator, taken against the live public sources with a
small seeded collection (eight sets, one sealed and one complete box each). The
tiles now live on the Dashboard, with **Update prices** starting a scan from
the Collection header's Actions menu.
These pictures exist because the numbers it shows are only trustworthy if you
can see what they are made of — and because "the price is the mean of every
contributing public source" is easier to check against a picture than against a
paragraph.

> The panel stays a compact Grafana-style summary: two price columns (sealed and
> opened), update status and report. The combined value is shown once in the
> Dashboard stat strip rather than repeated here. Some screenshots below show the
> earlier summary that compared against introduction price; those pictures are
> retained for reference.

Set the scene: **7 of 8 sets carry a price.** The eighth is a retired set whose
Brickset page publishes an RRP but no market block at all, so it reads as "no
price" rather than €0. That gap is deliberate and is what the captions are for.

## The headline

![The three headline cards: sealed today, opened today, and sealed plus opened, each with an up or down amount and percentage](screenshots/prices-headline.png)

The screenshot above shows the earlier three figures, each with its own movement
against what the same boxes cost at introduction. In the current Dashboard the
same three figures show movement against **Paid**, and the combined figure
equals Collection worth. They cover:

| Card | What it covers |
| --- | --- |
| **Sealed today** | each sealed mean × the **sealed** boxes you own |
| **Opened today** | each opened mean × the **opened** boxes you own |
| **Sealed + opened** | the two added: the collection sold both ways |

The earlier captions said *"7 of 8 sealed boxes priced"*; the current columns
caption the boxes they cover. In both versions a box with no market figure is
not captioned as if it were priced: the percentage divides by the baseline of
the boxes the figure actually covers, never the whole collection's.

## Where the figures come from

![The earlier source panel, listing each source in the order it is asked and how many sets it priced](screenshots/prices-sources.png)

Price providers are tried keyed-first: with `BRICKOWL_API_KEY` set, the keyed
BrickOwl API supplies the per-set estimate and public pages are not queried
while it answers. Without a keyed figure, every public source is asked and each
per-set estimate is the mean of the sources that answered it. The earlier source
panel screenshot above is retained for reference — the Dashboard section no
longer expands that list.

## The mean, with its workings

![A row's sealed price with its workings: each source's own figure behind the mean](screenshots/prices-mean-workings.png)

Hovering a price shows the mean and every figure that went into it. Two
marketplaces disagreeing about what a box is worth is information, so both
numbers are kept: a mean with no workings behind it is a number from nowhere.

## Sorting by what the boxes are worth

![The table sorted by sealed value, most valuable first](screenshots/prices-sorted.png)

The screenshot shows the earlier embedded per-set table. In the current UI those
per-set values are in the Collection list (whose sort menu still sorts by Worth),
and sets with no price stay `—` there rather than reading as €0.

## A rescan, and what it refused to hide

![The rescan-all progress state](screenshots/prices-rescan-running.png)

A full rescan runs up to 12 set lookups concurrently while each provider keeps
its own request pacing, so different APIs and network waits overlap without
bursting one host. Every market quote is also retained in `price_history`,
newest first, so older prices stay visible on each kit's page
(`GET /api/kits/{id}/prices`).

![The rescan report naming the sources that refused, with set counts](screenshots/prices-rescan-report.png)

The report keeps three outcomes apart, because collapsing them is how a screen
claims a total its rows do not support:

- **refreshed** — now carries a market figure
- **had no price** — read without error, but no source had a figure
- **failed** — the page could not be read

And it **names the sources that refused**. That line is the important one. A
blocked source contributes nothing to the mean, so without it the average quietly
covers fewer figures than the source list implies, and a one-source mean is
indistinguishable from a two-source one. In these screenshots it reports
BrickOwl refusing every set: BrickOwl serves `curl` a 200 with real euro lot
prices but answers `403` to the app's HTTP client — TLS-fingerprint/WAF bot
filtering, not rate limiting. The client is deliberately not tuned to impersonate
a browser to get past it; the refusal is reported instead. See
[`OPS.MD`](OPS.MD) for the measurements.

## On a phone

![The current prices tiles at phone width: the three headline cards stacked](screenshots/prices-phone.png)

The three headline cards stack, still carrying their own movement.

![The phone view scrolled to the per-set cards, showing each condition's provenance](screenshots/prices-phone-rows.png)

The table becomes one card per set, and the per-condition provenance follows the
price it explains rather than being collected into a legend.
