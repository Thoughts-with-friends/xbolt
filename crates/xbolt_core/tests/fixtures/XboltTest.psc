ScriptName XboltTest

String Property Greeting = "Hello there" Auto

Function SendAnimationEvent(String asEvent)
EndFunction

Function Show(String asText)
EndFunction

Function Run()
    Show("Plain text\nwith a line")
    SendAnimationEvent("IdleStop")
    String name = "Run"
EndFunction
