# The current prices popup, in pictures

Screenshots of the price estimator, taken against the live public sources with a
small seeded collection (eight sets, one sealed and one complete box each). The
popup opens from Collection → **Actions** → **View current prices**, or **Update
prices** starts a scan from the same menu. These pictures exist because the
numbers it shows are only trustworthy if you can see what they are made of — and
because "the price is the mean of every source" is easier to check against a
picture than against a paragraph.

> The popup is now a compact summary: headline cards, coverage caption and
> update status. Some screenshots below include the earlier embedded per-set
> table and source panel; those per-set New/Used figures now live in the
> Collection list and drive Worth now, and each headline card names the source
> behind its mean.

Set the scene: **7 of 8 sets carry a price.** The eighth is a retired set whose
Brickset page publishes an RRP but no market block at all, so it reads as "no
price" rather than €0. That gap is deliberate and is what the captions are for.

## The headline

![The three headline cards: sealed today, opened today, and sealed plus opened, each with an up or down amount and percentage](screenshots/prices-headline.png)

Three figures, each with its own movement against what the same boxes cost at
introduction:

| Card | What it covers |
| --- | --- |
| **Sealed today** | each sealed mean × the **sealed** boxes you own |
| **Opened today** | each opened mean × the **opened** boxes you own |
| **Sealed + opened** | the two added: the collection sold both ways |

The captions say *"7 of 8 sealed boxes priced"* rather than "8 boxes at the new
price", because a figure covering seven boxes must not be captioned as if it
covered all eight. The percentage on each card divides by the introduction price
of **the same boxes the figure covers** — never the whole collection's, which
would compare different boxes and make the percentage a fiction.

## Where the figures come from

![The earlier source panel, listing each source in the order it is asked and how many sets it priced](screenshots/prices-sources.png)

Every source is asked, not just the first to answer; the headline cards name the
sources behind each condition's mean. The earlier source panel screenshot above
is retained for reference — the popup no longer expands that list.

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

A full rescan walks the collection sequentially, 400 ms between sets and 250 ms
between sources, because a parallel burst is how a free public page starts
answering 429 to everybody.

![The rescan report naming the sources that refused, with set counts](screenshots/prices-rescan-report.png)

The report keeps three outcomes apart, because collapsing them is how a screen
claims a total its rows do not support:

- **refreshed** — now carries a market figure
- **had no price** — read without error, but no source had a figure
- **failed** — the page could not be read

And it **names the sources that refused**. That line is the important one. A
blocked source contributes nothing to the mean, so without it the average quietly
covers fewer figures than the source list implies, and a one-source mean is
indistinguishable from a three-source one. In these screenshots it reports
BrickOwl refusing every set: BrickOwl serves `curl` a 200 with real euro lot
prices but answers `403` to the app's HTTP client — TLS-fingerprint/WAF bot
filtering, not rate limiting. The client is deliberately not tuned to impersonate
a browser to get past it; the refusal is reported instead. See
[`OPS.MD`](OPS.MD) for the measurements.

## On a phone

![The current prices popup at phone width: the three headline cards stacked](screenshots/prices-phone.png)

The three headline cards stack, still carrying their own movement.

![The phone view scrolled to the per-set cards, showing each condition's provenance](screenshots/prices-phone-rows.png)

The table becomes one card per set, and the per-condition provenance follows the
price it explains rather than being collected into a legend.
