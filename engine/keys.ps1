# keys.ps1 - how ClaudeDo presses keys.
#
# Every key ClaudeDo presses for Claude goes through this script, and with it
# through System.Windows.Forms.SendKeys: a part of the .NET Framework that
# comes with Windows. Nothing is compiled here
# and no Windows function is called directly.
#
# Since 0.5.0 ClaudeDo starts it once for a task, with Windows PowerShell, and
# keeps it until the task ends, instead of starting it again for each text and
# each key combination. Starting Windows PowerShell took longer than most of
# the typing itself. The way each key is pressed is the same as before.
#
# What to press is not on the command line, not in the environment and not in
# a file. It comes in this process's standard input: a pipe that only ClaudeDo
# holds. A user name or a password out of ClaudeDo's vault comes the same way.
# Nothing in here writes what it presses anywhere: not to the screen, not to a
# log and not in an error.
#
# One job is one line, and right after it the characters to press:
#
#   JOB <mode> <enter> <pause> <hold> <length>
#
#   mode text    the characters are text, typed one at a time
#   mode keys    the characters are one key or key combination, already in
#                the spelling of SendKeys, such as ^c for Ctrl+C
#   enter 1      press Enter after the text
#   pause N      wait N milliseconds after each character
#   hold N       wait N milliseconds between the line GO and the first key
#   length N     how many characters follow the line
#
# It prints WARM once it is ready for its first job. For each job it prints
# READY once it has the whole job, and then waits for the line GO. Not one
# key goes out before that line. ClaudeDo sends GO right away, or, for a login
# out of the vault or out of 1Password, only after one more look at where the
# keyboard is; when that look says no, it ends this process and nothing of
# the job is pressed. ClaudeDo listens for the Esc key as its emergency stop;
# when the key to press is Esc itself, it lets go of Esc before its GO and
# asks for a short hold, so the press reaches the program in front and does
# not stop the task.
#
# The last line of a job is DONE:<n> or FAILED:<n>, where n is the number of
# characters that went out, or EMPTY when there was nothing to press. FAILED
# means Windows did not take a key. BROKEN means the line was not a job.
#
# The line END, or the end of its input, ends the script, and so does any
# line other than GO where GO is due. ClaudeDo ends this process the moment
# the user presses Esc, right after it typed a login, and when the task is
# over.

Add-Type -AssemblyName System.Windows.Forms

$utf8 = New-Object System.Text.UTF8Encoding($false)
$reader = New-Object System.IO.StreamReader([Console]::OpenStandardInput(), $utf8)

function Say([string]$word) {
    [Console]::Out.WriteLine($word)
    [Console]::Out.Flush()
}

# Text.
#
# Dead keys (circumflex 94, tilde 126, quote 34, apostrophe 39, backtick 96)
# wait for the next key on a Dutch or international keyboard layout and then
# melt into it. They are resolved with a digit, which no accent combines with:
# the character, then 0, then Backspace. That gives the bare character on a
# layout with dead keys and on one without.
function Write-Text([string]$keys, [int]$enter, [int]$pause) {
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
            # Windows did not take the key. Stop here: a text with a hole in it
            # is worse than a text that ends early.
            return "FAILED:$typed"
        }

        $typed++
        if ($pause -gt 0) { [Threading.Thread]::Sleep($pause) }
    }

    if ($enter -eq 1) {
        [Threading.Thread]::Sleep(30)
        try {
            [System.Windows.Forms.SendKeys]::SendWait('{ENTER}')
        } catch {
            return "FAILED:$typed"
        }
    }
    return "DONE:$typed"
}

Say 'WARM'

while ($true) {
    $head = $reader.ReadLine()
    if ($null -eq $head -or $head -eq 'END') { break }

    $parts = $head.Split(' ')
    if ($parts.Length -ne 6 -or $parts[0] -ne 'JOB') {
        # Not a job: ClaudeDo and this script do not speak the same language,
        # so nothing more is pressed.
        Say 'BROKEN'
        break
    }
    $mode   = $parts[1]
    $enter  = [int]$parts[2]
    $pause  = [int]$parts[3]
    $hold   = [int]$parts[4]
    $length = [int]$parts[5]

    # not through a cmdlet: module logging would note the length of each text
    $buffer = [char[]]::new($length)
    $got = 0
    while ($got -lt $length) {
        $count = $reader.Read($buffer, $got, $length - $got)
        if ($count -le 0) { break }
        $got += $count
    }
    if ($got -lt $length) {
        # the input ended in the middle of a job: nothing of it is pressed
        break
    }
    $keys = -join $buffer
    [Array]::Clear($buffer, 0, $buffer.Length)

    # The whole job is here. Not one key goes out before ClaudeDo says GO.
    Say 'READY'
    $go = $reader.ReadLine()
    if ($go -ne 'GO') {
        # anything else, or the end of the input: nothing of this job is pressed
        break
    }

    if ($keys.Length -eq 0 -and $enter -ne 1) {
        Say 'EMPTY'
        continue
    }

    if ($hold -gt 0) { [Threading.Thread]::Sleep($hold) }

    if ($mode -eq 'keys') {
        try {
            [System.Windows.Forms.SendKeys]::SendWait($keys)
            $result = 'DONE:1'
        } catch {
            $result = 'FAILED:0'
        }
    } else {
        $result = Write-Text $keys $enter $pause
    }
    $keys = $null
    Say $result
}
