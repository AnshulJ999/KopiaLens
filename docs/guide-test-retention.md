# Test a retention policy before using it

Changing [retention](glossary.md#retention) is the cleanest way to free space, but a mistake deletes restore points you can't get back. This guide tries a policy first, sees exactly what it would keep and free, and only then applies it.

## 1. See what you keep today

1. Open the **Snapshots** tab and pick a source, or **All sources**.
2. Look at the **Retention** column. It shows why kopia keeps each snapshot, for example `daily-3` or `monthly-2`. A snapshot with no reason and no pin goes the next time kopia backs up that source.

## 2. Try a new policy

1. Select **Simulate retention…**. The row **In force** shows the numbers kopia uses now.
2. Type the numbers you want to try below them. A box you leave empty stays as it is.

Simulate shows at once how many snapshots stay and go, and what that frees. Nothing changes in the repository ([Simulate](simulate.md)).

Try a few versions. For example, compare keeping 12 monthly snapshots with keeping 24.

## 3. Check the total

With **All sources**, the line above the table gives the total. When sources share data, it differs from the sources' figures added up, because shared data comes back only when every source deletes it.

## 4. Protect what must stay

Before you apply a tighter policy, pin any snapshot you want to keep whatever happens, for example the last one before a big change:

1. Select it in the **Snapshots** tab.
2. Right-click and select **Pin…**.

Retention never removes a pinned snapshot.

## 5. Apply it

For one source:

1. Select **Apply…** in Simulate.
2. Choose **Only this folder**, or the policy it follows today, which changes every folder that follows it.
3. Look through the snapshots that go, then select **Save policy…**.

For several sources, select them in the table and choose **Apply to … sources…**.

Kopia deletes the dropped snapshots after its next backup of each source. To delete them right away, choose **Save and delete now…** instead. The space comes back after the next full maintenance ([When the space comes back](space.md#when-the-space-comes-back)).

## Related

- [Simulate](simulate.md)
- [Policy editor](policy-editor.md#retention)
- [Snapshots](snapshots.md)
