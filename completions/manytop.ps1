# Dot-source this file from $PROFILE to register ManyTop completions.
Register-ArgumentCompleter -Native -CommandName 'manytop', 'manytop.exe' -ScriptBlock {
    param($wordToComplete, $commandAst, $cursorPosition)

    $previous = @()
    $current = ''
    $unchanged = " "
    foreach ($arg in ($commandAst.CommandElements | Select-Object -Skip 1)) {
        $extent = $arg.Extent
        if ($extent.StartOffset -ge $cursorPosition) { break }
        # Use the parsed literal value for quoted words. Never evaluate an AST.
        $value = if ($arg -is [System.Management.Automation.Language.StringConstantExpressionAst]) {
            $arg.Value
        } else {
            $extent.Text
        }
        if ($extent.EndOffset -lt $cursorPosition) {
            $previous += $value
            continue
        }
        $unchanged = $extent.Text
        $current = $value
        if ($extent.EndOffset -gt $cursorPosition) {
            $current = $extent.Text.Substring(0, $cursorPosition - $extent.StartOffset).TrimStart([char[]]@("'", '"'))
        }
        break
    }

    $lines = @(& manytop --complete @previous "--current=$current" 2>$null)
    foreach ($line in $lines) {
        $parts = $line -split "`t", 2
        if ($parts[0] -eq '@files') {
            $prefix = if ($parts.Count -gt 1) { $parts[1] } else { '' }
            $path = $current.Substring($prefix.Length).TrimStart([char[]]@("'", '"'))
            foreach ($item in [System.Management.Automation.CompletionCompleters]::CompleteFilename($path)) {
                [System.Management.Automation.CompletionResult]::new(
                    $prefix + $item.CompletionText, $item.ListItemText, $item.ResultType, $item.ToolTip)
            }
        } else {
            $kind = if ($parts[0].StartsWith('-')) { 'ParameterName' } else { 'ParameterValue' }
            $tip = if ($parts.Count -gt 1 -and $parts[1]) { $parts[1] } else { $parts[0] }
            [System.Management.Automation.CompletionResult]::new($parts[0], $parts[0], $kind, $tip)
        }
    }
    # Returning no objects would prompt PowerShell to offer unrelated files.
    # Preserve the literal token including any quotes.
    if (!$lines.Count) {
        $unchanged
    }
}
