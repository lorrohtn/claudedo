# keys.ps1 - how ClaudeDo presses keys.
#
# Every key ClaudeDo presses for Claude goes through this script, and with it
# through System.Windows.Forms.SendKeys: a part of the .NET Framework that
# comes with Windows. Nothing is compiled here
# and no Windows function is called directly.
#
# ClaudeDo starts it with Windows PowerShell, once for each text and for each
# key combination, and gives it the four parameters below.
#
# What to press is not on the command line and not in a file. It comes in the
# environment variable CLAUDEDO_KEYS of this one process, and the script
# empties that variable as soon as it has read it. A user name or a password
# out of ClaudeDo's vault comes the same way. So nothing in here writes what
# it presses anywhere: not to the screen, not to a log and not in an error.
#
#   -mode text   CLAUDEDO_KEYS is text. It is typed one character at a time.
#   -mode keys   CLAUDEDO_KEYS is one key or key combination, already in the
#                spelling of SendKeys, such as ^c for Ctrl+C.
#   -enter 1     Press Enter after the text.
#   -pause N     Wait N milliseconds after each character.
#   -hold N      Wait N milliseconds between the line READY and the first key.
#
# It prints READY when the first key is about to go out. ClaudeDo listens for
# the Esc key as its emergency stop; when the key to press is Esc itself,
# ClaudeDo asks for a short hold and lets go of Esc for that one press, so
# the press reaches the program in front and does not stop the task.
#
# The last line it prints is DONE:<n> or FAILED:<n>, where n is the number of
# characters that went out. It ends with 0 when everything was pressed, with 2
# when there was nothing to press and with 3 when Windows did not take a key.
#
# ClaudeDo ends this process the moment the user presses Esc.

param(
    [string]$mode = 'text',
    [int]$enter = 0,
    [int]$pause = 0,
    [int]$hold = 0
)

$keys = [Environment]::GetEnvironmentVariable('CLAUDEDO_KEYS')
[Environment]::SetEnvironmentVariable('CLAUDEDO_KEYS', $null)
if ($null -eq $keys) { $keys = '' }

if ($keys.Length -eq 0 -and $enter -ne 1) {
    Write-Host 'FAILED:0'
    exit 2
}

Add-Type -AssemblyName System.Windows.Forms

# The first key is about to go out: say so, and wait when asked to.
[Console]::Out.WriteLine('READY')
[Console]::Out.Flush()
if ($hold -gt 0) { [Threading.Thread]::Sleep($hold) }

if ($mode -eq 'keys') {
    try {
        [System.Windows.Forms.SendKeys]::SendWait($keys)
    } catch {
        Write-Host 'FAILED:0'
        exit 3
    }
    Write-Host 'DONE:1'
    exit 0
}

# Text.
#
# Dead keys (circumflex 94, tilde 126, quote 34, apostrophe 39, backtick 96)
# wait for the next key on a Dutch or international keyboard layout and then
# melt into it. They are resolved with a digit, which no accent combines with:
# the character, then 0, then Backspace. That gives the bare character on a
# layout with dead keys and on one without.
$typed = 0
foreach ($char in $keys.ToCharArray()) {
    $code = [int][char]$char

    # CR is dropped, so a line break is one Enter however it was written.
    if ($code -eq 13) { continue }

    $sendKey = $null
    $isDead  = $false
    switch ($code) {
        10  { $sendKey = '{ENTER}' }                       # line break
        9   { $sendKey = '{TAB}' }                         # Tab
        94  { $sendKey = '{^}'; $isDead = $true }          # ^
        126 { $sendKey = '{~}'; $isDead = $true }          # ~
        34  { $sendKey = '"';  $isDead = $true }           # "
        39  { $sendKey = [string][char]39;  $isDead = $true }  # '
        96  { $sendKey = [string][char]96;  $isDead = $true }  # backtick
        43  { $sendKey = '{+}' }                           # +
        37  { $sendKey = '{%}' }                           # %
        40  { $sendKey = '{(}' }                           # (
        41  { $sendKey = '{)}' }                           # )
        123 { $sendKey = '{{}' }                           # {
        125 { $sendKey = '{}}' }                           # }
        91  { $sendKey = '{[}' }                           # [
        93  { $sendKey = '{]}' }                           # ]
        default { $sendKey = [string]$char }
    }

    try {
        [System.Windows.Forms.SendKeys]::SendWait($sendKey)
        if ($isDead) {
            [System.Windows.Forms.SendKeys]::SendWait('0')
            [System.Windows.Forms.SendKeys]::SendWait('{BACKSPACE}')
        }
    } catch {
        # Windows did not take the key. Stop here: a text with a hole in it is
        # worse than a text that ends early.
        Write-Host "FAILED:$typed"
        exit 3
    }

    $typed++
    if ($pause -gt 0) { [Threading.Thread]::Sleep($pause) }
}

if ($enter -eq 1) {
    [Threading.Thread]::Sleep(30)
    try {
        [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
    } catch {
        Write-Host "FAILED:$typed"
        exit 3
    }
}

Write-Host "DONE:$typed"
exit 0
