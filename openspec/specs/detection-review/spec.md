# detection-review Specification

## Purpose

The "Detected" screen and its settings: where the user sees what restgeld found, decides quickly
what is right, and adjusts series that are almost right.

## Requirements

### Requirement: Screen sections
The "Detected" screen SHALL show, in one column: "To review" (detected, undecided series, highest confidence first), "Detected with certainty" (certain and confirmed series), and collapsed lists "Rejected" and "Ended" with their counts. Transfers SHALL not appear here; the settlement is handled on "Accounts".

#### Scenario: Mixed state
- **WHEN** there are 5 undecided, 3 certain, 1 confirmed, 2 rejected and 1 ended series
- **THEN** "To review" shows 5 cards, "Detected with certainty" 4 cards, and the collapsed lists read 2 and 1

### Requirement: Series card
Each card SHALL be a wide, flat row showing: name, rhythm in words, status tag, a mini bar chart of the last 8 amounts, the basis (occurrence summary or estimate choice), confidence as number and bar, expected amount with its period, and actions.

#### Scenario: Fixed series card
- **WHEN** "Stadtwerke" is monthly around the 15th at −85 EUR with 7 occurrences and confidence 92
- **THEN** its card reads "monthly, around the 15th", "7 occurrences, always the same", "Confidence 92%", "−€85" and "per month"

### Requirement: Status tag
Undecided cards SHALL show "Counts, not yet confirmed" when they count under the current mode and threshold, otherwise "Does not count yet". Certain cards SHALL show "Certain, counts automatically"; confirmed cards "Confirmed". Changing mode or threshold SHALL update the tags at once.

#### Scenario: Switch mode
- **WHEN** the user switches from "Automatic" to "Only after confirmation"
- **THEN** every undecided card's tag changes to "Does not count yet"

### Requirement: Accept and reject
Undecided cards SHALL have square, rounded red ✗ and green ✓ buttons. ✓ SHALL confirm the series, ✗ SHALL reject it. The card SHALL fly out to the right on ✓ and to the left on ✗, the gap SHALL close, and the whole motion SHALL finish within 250 ms.

#### Scenario: Confirm
- **WHEN** the user clicks ✓ on "Spotify"
- **THEN** the card leaves to the right within 250 ms, "Spotify" appears under "Detected with certainty" as "Confirmed", and the badge count drops by one

#### Scenario: Reject
- **WHEN** the user clicks ✗ on "Sportverein"
- **THEN** the card leaves to the left, the series moves to "Rejected" and stops counting

### Requirement: Undo
After accept or reject a toast SHALL name the action and series with an "Undo" button for 5 seconds. Undo SHALL restore the previous state and bring the card back from the side it left.

#### Scenario: Undo reject
- **WHEN** the user rejects "Fuel" and clicks "Undo" within 5 seconds
- **THEN** "Fuel" is undecided again and its card slides back in from the left

### Requirement: Estimate choice for groups
Group cards SHALL show "Forecast uses" with two options that display their amounts, "Average <amount>" and "Cautious <amount>", default Cautious. Choosing one SHALL update the card's expected amount at once and SHALL be kept.

#### Scenario: Choose average
- **WHEN** the supermarket group shows "Average €72" and "Cautious €84" and the user picks Average
- **THEN** the card's amount changes from −€84 to −€72

### Requirement: Edit series
Every card SHALL offer "Edit" to change name, cadence, anchor day and, for fixed series, the amount; the edit dialog SHALL also offer "Reject", also for certain series. Edited values SHALL override detected ones until "Reset to detected" is used. Editing an undecided series SHALL also confirm it.

#### Scenario: Correct the amount
- **WHEN** the user edits the salary amount to 3,700 EUR
- **THEN** the series uses 3,700 EUR from then on, also after the next import

### Requirement: Edited rhythm
For a spending group the rhythm choice SHALL offer only "Weekly" and "Monthly", and the group SHALL then be summed per week or per month. An edited rhythm of an automatic fixed series SHALL also decide when it has ended: two periods of the edited cadence plus its tolerance after the last booking. Saving the dialog again with the rhythm unchanged SHALL keep the stored rhythm.

#### Scenario: Supermarket per month
- **WHEN** the user opens "Edit" on the weekly supermarket group and picks "Monthly"
- **THEN** only "Weekly" and "Monthly" were offered, and the card shows the group's monthly sums with "per month"

#### Scenario: Edited to quarterly
- **WHEN** a series detected as monthly was last booked on 15 Aug, the user edited its rhythm to quarterly, and the data date is 1 Dec
- **THEN** the series is not ended; without a new booking it ends once the data date is after 22 Feb (two quarters plus 7 days)

#### Scenario: Saving again
- **WHEN** the user edited a monthly series to quarterly and later opens "Edit" again and changes only the name
- **THEN** the series stays quarterly

### Requirement: Merge groups
Group cards SHALL offer "Merge with…" listing other groups and spending candidates. Merging SHALL form one group over all their transactions with one name chosen by the user, and SHALL persist.

#### Scenario: Fuel stations
- **WHEN** the user merges "Aral" into "Shell" and names the group "Fuel"
- **THEN** one group "Fuel" exists whose amounts are computed over both stations' transactions

### Requirement: Restore
Cards in "Rejected" and "Ended" SHALL offer "Restore", which makes the series undecided again (rejected) or active again (ended).

#### Scenario: Restore rejected
- **WHEN** the user restores "Sportverein" from "Rejected"
- **THEN** it appears under "To review" again

### Requirement: Show transactions
Clicking a card outside its buttons SHALL open "Transactions" filtered to that series' transactions.

#### Scenario: Inspect supermarket
- **WHEN** the user clicks the supermarket card body
- **THEN** "Transactions" lists only the transactions of that group

### Requirement: Detection mode setting
The settings section "Forecast" SHALL offer "Detected transactions: Automatic / Only after confirmation" (default Automatic) with a hint explaining the effect. Under a collapsed "Advanced" it SHALL offer a confidence threshold slider from 0 to 100 (default 0) that applies only in Automatic mode.

#### Scenario: Threshold
- **WHEN** the mode is Automatic, the threshold is 80, and a series has confidence 64
- **THEN** that series does not count and its tag reads "Does not count yet"

### Requirement: Empty review
When nothing waits for review the "To review" section SHALL show "All reviewed.".

#### Scenario: Last card accepted
- **WHEN** the user confirms the last undecided series
- **THEN** "To review" shows "All reviewed." and the "Detected" badge disappears

### Requirement: Select bookings
"Transactions" SHALL show a checkbox on every booking that is not a transfer, and one in the header that selects all visible ones (filters and search applied) or clears them when all are selected. While bookings are selected, a bar SHALL show their number, "Make recurring" and "Clear selection". The selection SHALL survive filter changes and SHALL be cleared when a series is created.

#### Scenario: Select what the search shows
- **WHEN** the user searches "telefon", ticks the header box and unticks two bookings
- **THEN** the other phone bookings are selected and the bar shows their number

### Requirement: Make recurring
Clicking a booking that is not a transfer, or "Make recurring" in the bar, SHALL open "Make recurring" for those bookings. It SHALL show the series they belong to, the amount range of the new series, a rhythm choice led by "Auto" (naming the rhythm the bookings fit, not selectable without one, preset when there is one), the amount choice "Average", "Latest" or "Highest" with each value (preset "Average"), and "Create series".

#### Scenario: Make a booking recurring
- **WHEN** the user clicks a booking in no series, chooses "Yearly" and "Create series"
- **THEN** the booking shows the new series as tag and the series counts in the forecast

#### Scenario: Varying phone bills
- **WHEN** the user selects four monthly phone bills of 44.10, 52.90, 49.60 and 56.00 EUR and keeps "Auto" and "Average"
- **THEN** the dialog shows "Auto: Monthly" and "Average €50.65", and the new series expects 50.65 EUR monthly

### Requirement: Other bookings in the range
When other bookings of the counterparty lie in the amount range (and are neither taken out of every series nor in another own series), the dialog SHALL offer to take them too: on for a single booking, off for a selection of several. Left out, they SHALL be taken out of every series. Own series of selected bookings SHALL be replaced by the new one.

#### Scenario: A fee left out
- **WHEN** the user selected four phone bills but not a 49.95 EUR fee of the same contract and creates the series
- **THEN** the fee belongs to no series

### Requirement: Purpose text
The dialog SHALL offer "Only if the purpose contains:", off by default, with a field filled with the latest selected booking's remittance for the user to shorten. "Create series" SHALL be refused while the text is missing from a selected booking, and the dialog SHALL say from how many.

#### Scenario: Text with a date
- **WHEN** the user turns the purpose text on and keeps the latest remittance "Festnetz Vertragskonto 4711 Rechnung 11.2026"
- **THEN** the dialog says the text is missing from 3 of the selected bookings and "Create series" does nothing until the user shortens it to "Festnetz Vertragskonto 4711"

### Requirement: No series across counterparties
When the selected bookings belong to different counterparties, or one has no counterparty key, the dialog SHALL say so and SHALL offer no "Create series".

#### Scenario: Phone bill and pharmacy
- **WHEN** the user selects a phone bill and a pharmacy purchase and opens "Make recurring"
- **THEN** the dialog explains that a series belongs to one counterparty

### Requirement: Own series in the dialog
For a single booking of a user series the dialog SHALL offer "Delete own series" instead of the rule; "Edit" of a user series SHALL offer the same in place of "Reject". Escape and "Cancel" SHALL close the dialog without change.

#### Scenario: Delete an own series
- **WHEN** the user clicks a booking of their own series and "Delete own series"
- **THEN** the series is gone and its bookings show no tag
