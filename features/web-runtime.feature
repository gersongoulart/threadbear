Feature: Built-in WebKit on macOS
  Threadbear opens embedded pages on a fresh Mac without a runtime download.

  Background:
    Given the app is connected to a runner with the demo threads

  @foundation.webruntime @web-runtime
  Scenario: WebKit is built in and draws without installation
    When I open Settings
    Then Settings says the web runtime is "WebKit · Built into macOS"
    And the web runtime draws a page with no window

  @foundation.webruntime @rich.mermaid @rich.fullsize @web-runtime
  Scenario: A diagram renders and opens full size without installing a runtime
    When I open the thread "Morning brief"
    And a reply with a mermaid diagram streams in
    Then the reply shows its mermaid block drawn
    When I press "Open it full size in its own window" on the box
    Then the diagram is open in a window of its own
