# Packing for the *coast*

Two days, **one bag each**. This page is Markdown: change it on the left, and what it shows on the right follows. The
crate that shows it is part of [frit](https://github.com/plish-plash/frit), and bare addresses such as
https://commonmark.org are links too. Links can also lead to a section: [the trains](#trains), or
[the days](#counting-the-days).

## What to bring

- [x] Tickets
- [ ] Towels, ~~two~~ three
- [ ] Something to read
  - a novel
  - `man bash`

Then, in the morning:

1. Close the windows.
2. Water the plants:
   - the fern, *a lot*
   - the cactus, not at all
3. Leave the key with the neighbors.

### Trains

| Train | Leaves | Arrives | Notes |
| :--- | ---: | ---: | --- |
| IC 512 | 8:04 | 10:31 | Seats are reserved, in carriage 7, by the window |
| RE 9 | 9:30 | 12:45 | Change at the harbor |
| **RE 11** | 11:30 | 14:45 | The last one with [bicycles](bicycles.md) |

> The tide is out at noon, and the path to the lighthouse is dry for two hours.
>
> > Bring boots anyway.

## Counting the days

```rust
fn days(from: Date, to: Date) -> i64 {
    // Both ends count: a trip from Saturday to Sunday takes two days, however late the train leaves on the first one.
    (to - from).whole_days() + 1
}
```

---

What looks like HTML, such as Vec<T>, is shown as it is written, and pictures are links:
![the lighthouse at low tide](lighthouse.jpg)
