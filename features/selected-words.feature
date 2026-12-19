Feature: Words selected in a reply
  As someone reading what an agent wrote
  I want to do something with the words I select
  So I can ask about them, answer them, or take them elsewhere with their links

  Background:
    Given the app is connected to a runner with the demo threads

  @rich.copy
  Scenario: ⌘C copies only the two highlighted bullets
    When I open the thread "Morning brief"
    And the following reply streams in
      """
      - Skip this one
      - **Alice** read [notes](https://example.com/a) in **`README.md`**
      - **Bob** read [more](https://example.com/b?id=2)
      - Skip this too
      """
    And I drag across the reply lines from "Alice read notes" through "Bob read more"
    And I press ⌘C
    Then the clipboard text is exactly
      """
      - **Alice** read [notes](https://example.com/a) in **`README.md`**
      - **Bob** read [more](https://example.com/b?id=2)
      """

  @rich.copy
  Scenario: Copy keeps paragraph breaks in the middle of a reply
    When I open the thread "Morning brief"
    And the following reply streams in
      """
      Introduction

      Read the [guide](https://example.com/guide) for ``a`b``.

      See [PR 12](https://github.com/o/r/pull/12) and [tests pass](work:npm test).

      Ship **today**.

      Conclusion
      """
    And I drag across the reply lines from "Read the guide" through "Ship today." and right-click
    Then exactly one context menu offers "Copy | Copy message"
    When I press "Copy"
    Then the clipboard text is exactly
      """
      Read the [guide](https://example.com/guide) for ``a`b``.

      See [PR 12](https://github.com/o/r/pull/12) and [tests pass](work:npm%20test).

      Ship **today**.
      """

  @rich.copy
  Scenario: Copy closes the formatting around a single selected word
    When I open the thread "Morning brief"
    And a reply saying "**Ship today** after review." streams in
    And I double-click the first word of the reply and right-click it
    Then exactly one context menu offers "Copy | Copy message"
    When I press "Copy"
    Then the clipboard text is exactly
      """
      **Ship**
      """

  @rich.selectionbar @rich.copy
  Scenario: Copy on the bar over selected words copies them with their links
    When I open the thread "Morning brief"
    And a reply saying "Ship the [release notes](https://example.com/notes) **today**." streams in
    And I select "Ship the release notes today." in the reply
    Then the bar shows over the words
    When I press "copy" on the bar over "Ship the release notes today."
    Then the clipboard holds "Ship the [release notes](https://example.com/notes) **today**."

  @rich.selectionbar
  Scenario: Quote on the bar puts the words in my reply as a quote
    When I open the thread "Morning brief"
    And a reply saying "Ship the [release notes](https://example.com/notes) **today**." streams in
    And I press "quote" on the bar over "Ship the release notes today."
    Then the composer starts with a quote of "Ship the release notes today."

  @rich.explain
  Scenario: Explain on the bar explains the words beside the thread
    When I open the thread "Morning brief"
    And a reply saying "Ship the [release notes](https://example.com/notes) **today**." streams in
    And I press "explain" on the bar over "Ship the release notes today."
    Then the pane explains "Ship the release notes today." with "is what the agent called this step"

  # A follow-up asked the runner through the pane's own entity from inside
  # the pane's update, and GPUI aborts on that: every follow-up took the app
  # down until 18 Nov (explain_pane.rs, `fetch_explanation`). GPUI's only, as
  # the Swift app is frozen and its script has no way to ask one.
  @rich.explain
  Scenario: A follow-up question in the pane gets its own answer
    When I open the thread "Morning brief"
    And a reply saying "Ship the [release notes](https://example.com/notes) **today**." streams in
    And I press "explain" on the bar over "Ship the release notes today."
    Then the pane explains "Ship the release notes today." with "is what the agent called this step"
    When I ask the follow-up "Why today?" in the pane
    Then the pane explains "Ship the release notes today." with "Why today? That's the mock runner's answer to a follow-up."

  @rich.copy
  Scenario: ⌘C on selected words copies them with their links
    When I open the thread "Morning brief"
    And a reply saying "Ship the [release notes](https://example.com/notes) **today**." streams in
    And I select "Ship the release notes today." in the reply
    And I press ⌘C
    Then the clipboard holds "Ship the [release notes](https://example.com/notes) **today**."
