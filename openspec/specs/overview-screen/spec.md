# overview-screen Specification

## Purpose

The "Overview" screen: the first thing the user sees, answering how much is free to spend and
showing how the balance went and will go.

## Requirements

### Requirement: Free-to-spend hero
The screen SHALL open with "Free to spend" and the amount in very large type, followed by a sentence stating that this amount can be spent or invested now while staying above the buffer until the horizon end even in the cautious case, naming buffer and end month. Changes of the amount SHALL count to the new value within 450 ms.

#### Scenario: Hero text
- **WHEN** free to spend is 2,350 EUR, the buffer 1,000 EUR, the horizon ends December 2027
- **THEN** the hero shows "€2 350" and a sentence naming "December 2027" and "€1 000"

### Requirement: Key facts
Next to the hero the screen SHALL show three facts: "Balance today" (total of all accounts at the data date), "Lowest point" (lowest cautious total with date), and "In 12 months" (expected total at the horizon end with the cautious-to-optimistic range); the last label SHALL follow the horizon setting.

#### Scenario: Facts
- **WHEN** the forecast is computed
- **THEN** the three facts show the total, the lowest cautious point with its date, and the end value with its range

### Requirement: Balance chart
A chart SHALL show the real past balance as a solid line, a "Today" marker, the expected future as a line in the accent colour, the band between cautious and optimistic, the buffer as a dashed line with a tinted zone below it, and a marked lowest cautious point with its amount. A legend SHALL name each element.

#### Scenario: Chart elements
- **WHEN** the overview shows data with past and future
- **THEN** the past line ends at the data date, the expected line and band start there, the "Today" marker sits at today, and the lowest point carries a label with its amount

### Requirement: Past range
The chart SHALL show the past 6 months by default, selectable 3, 6 or 12 months, limited to the imported history.

#### Scenario: 12 months back
- **WHEN** the user selects 12 months of past and 18 months are imported
- **THEN** the chart starts 12 months before today

### Requirement: Account switch
A segmented control above the chart SHALL switch between "All accounts" and each account. Hero and facts SHALL always refer to all accounts.

#### Scenario: Checking account view
- **WHEN** the user selects the checking account
- **THEN** the chart shows the checking account's past and forecast including monthly settlement drops, while the hero still shows the total free amount

### Requirement: Hover details
Hovering the chart SHALL show a vertical guide and a tooltip with the date and, in the past, the balance, or in the future, the expected balance and the cautious-to-optimistic range. The tooltip SHALL follow the pointer without delay.

#### Scenario: Future day
- **WHEN** the pointer rests on 9 Jun 2027
- **THEN** the tooltip shows that date, "Expected" with the amount, and "Range" with the lower and upper amounts

### Requirement: Chart motion
When the screen opens or the data changes, the lines SHALL draw from left to right and the band SHALL fade in, all within 450 ms; hovering SHALL not animate. With reduced motion the chart SHALL appear at once.

#### Scenario: Open overview
- **WHEN** the user switches to "Overview"
- **THEN** the chart is fully drawn within 450 ms

### Requirement: Next 30 days
Below the chart a list SHALL show forecast events of the next 30 days (date, name, short note such as "detected with certainty" or "cautious estimate", amount). Settlements SHALL appear as "Transfer" with a zero amount ("±€0" in Euro) in the total view.

#### Scenario: Upcoming rent
- **WHEN** rent is expected on 1 Jan and today is 10 Dec
- **THEN** the list contains "1 Jan", "Rent", "detected with certainty", "−€1 150"

### Requirement: Review hint
When detections wait for review, a card SHALL say how many there are and whether they already count under the current mode, with a button "Review now" opening "Detected". The card SHALL be hidden when none wait.

#### Scenario: Five waiting in Automatic mode
- **WHEN** 5 detections wait and the mode is Automatic
- **THEN** the card says that 5 detected transactions already count but are not yet confirmed

### Requirement: Warnings
The tight warning and the stale-data note from the forecast SHALL be shown directly under the hero, the tight warning with its date and shortfall. When accounts have no known balance, a notice under the hero SHALL name them: "No balance is known for <names>, so the forecast starts there at <zero in the app's currency>. Enter the balance under Accounts." with the button "Go to Accounts".

#### Scenario: Tight in March
- **WHEN** the cautious total drops below the buffer on 2 Mar 2027 by 400 EUR
- **THEN** a warning under the hero reads that it gets tight on 2 Mar 2027 by 400 €

#### Scenario: Savings account without balance
- **WHEN** the language is English and the account "Savings" was imported from files without balance elements and no balance was entered
- **THEN** a notice under the hero reads "No balance is known for Savings, so the forecast starts there at €0. Enter the balance under Accounts." and its button "Go to Accounts" opens "Accounts"
