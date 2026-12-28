function __manytop_complete
    set -l words (commandline -opc)
    set -l current (commandline -ct)
    set -l replies (command manytop --complete $words[2..-1] "--current=$current" 2>/dev/null)
    if string match -q '@files*' -- $replies[1]
        set -l prefix (string replace -r '^@files\t?' '' -- $replies[1])
        set -l path (string replace -r '^--file=' '' -- "$current")
        for file in (__fish_complete_path "$path")
            printf '%s\n' "$prefix$file"
        end
    else
        printf '%s\n' $replies
    end
end

complete -c manytop -f -a '(__manytop_complete)'
