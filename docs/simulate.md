# Simulate

Simulate shows what a [retention](glossary.md#retention) would keep, what it would delete, and how much space that frees. Trying numbers changes nothing. When you like the result, you can apply it from the same page.

![Screenshot: Simulate with the numbers in force, the numbers to try, and the result](images/simulate.png)

## Try a retention for one source

1. Open **Snapshots** and select **Simulate retention…**. Simulate shares its source with the Snapshots tab.
2. Look at the row **In force**: the numbers kopia uses for this source now. After them you see the policy they come from. Select its name to open it.
3. Type other numbers into the row **Your try**: **Latest**, **Hourly**, **Daily**, **Weekly**, **Monthly**, **Annual**. The result follows as you type.

A box you leave empty stays as it is in force. **Start from** fills the boxes with one of the ready-made choices, such as **Kopia's default** or **Light**, or empties them again. **Save these numbers…** in the same menu keeps your own numbers under a name, and they stand there from then on.

Pinned snapshots are always kept, whatever the numbers say.

### What it shows

The line under the numbers sums up the result: how many snapshots stay and go, and the space that frees. The bars show the same over time, with one bar for each day, week, month, or year that has snapshots.

The table lists every snapshot. The ones that would be deleted come first, the biggest saving first.

| Column | What it means |
|---|---|
| **Snap time** | When the snapshot was taken |
| **Result** | **kept** or **deleted** |
| **Why kept** | kopia's reasons for keeping it, such as `latest-1` or `daily-3` |
| **Reclaimable** | The space deleting only this snapshot gives back. It fills in when KopiaLens has worked it out |
| **Description** | The snapshot's description |
| **Pins** | Its [pins](glossary.md#pin) |
| **ID** | The snapshot's ID |

## Apply it

Select **Apply…**. First choose what to change:

- **Only this folder** gives the folder a retention of its own, with all six numbers. Later changes of other policies don't affect it.
- **The policy it follows today** changes only the numbers you typed, in the policy each one comes from. Every folder that follows that policy changes too. The window names them.

The window then shows what goes. **By folder** lists each folder with its snapshots before and after, and what it frees. **One by one** lists every snapshot. Save it in one of two ways:

- **Save policy…** changes only the policy. Kopia deletes the snapshots after its next backup of each folder. Until then you can change the policy back and lose nothing.
- **Save and delete now…** saves the policy, then deletes the listed snapshots right away. Deleted snapshots can't be brought back.

KopiaLens backs up your policies before it saves. The space comes back after the next full maintenance ([When the space comes back](space.md#when-the-space-comes-back)).

## Try a retention for all sources

Choose **All sources** at the top. The boxes start empty, so every source stays as it is. A number you type counts for every source, and everything you leave empty stays as it is in force for each of them. For example, type `50` under **Latest** to see what keeping the latest 50 snapshots does everywhere.

| Column | What it means |
|---|---|
| **Source** | The folder kopia backs up |
| **In force** | The six numbers kopia uses for it now |
| **From** | The policies those numbers come from |
| **Total** | Snapshots of this source today |
| **Keep** | Snapshots that would stay |
| **Delete** | Snapshots that would go |
| **Reclaimable** | The space deleting them gives back |
| **Pins** | Pinned snapshots, which are kept anyway |

The line above the table gives the total. It is often more than one source's figure suggests, and it can differ from all the figures added up:

- A source's **Reclaimable** counts only what that source alone gives back.
- Data that two sources share comes back only when both delete it, so it appears only in the total. The line says how much is shared.

To go on with one source, double-click its row. To change several, select them and choose **Apply to … sources…**. **Edit several** opens in the [Policies](policies.md#other-actions) tab with the sources ticked and your numbers filled in. Check what it deletes there, then save.

## How exact it is

KopiaLens works out which snapshots stay with its own copy of kopia's retention rules. Every index run checks that copy against what kopia itself reports for each source. The space figures come from the last [index run](glossary.md#index-run).

**Export CSV** in the **…** menu saves the table.

## Related

- [Test a retention policy before using it](guide-test-retention.md)
- [Snapshots](snapshots.md)
- [Policy editor](policy-editor.md#retention)
- [How KopiaLens counts space](space.md)
