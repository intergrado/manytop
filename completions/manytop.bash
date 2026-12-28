# Bash splits --option=value, user@host and IPv6 addresses at word breaks.
# Reassemble them for ManyTop, then return only the part Readline replaces.
_manytop() {
    local -a args=()
    local i part prefix= previous= value detail path
    local current=${2-"${COMP_WORDS[COMP_CWORD]}"}
    COMPREPLY=()
    for ((i=1; i<=COMP_CWORD; i++)); do
        part=${COMP_WORDS[i]}
        if [[ -z $part || ( $part == *[!@:=]* && $previous == *[!@:=]* ) ]]; then
            [[ -z $prefix ]] || args+=("$prefix")
            prefix=
        fi
        if ((i < COMP_CWORD)) || [[ -n $part && $part != *[!@:=]* ]]; then
            prefix+=$part
        fi
        previous=$part
    done
    # Readline includes a leading @ in the fragment for user@host.
    [[ $current != @* ]] || prefix=${prefix%@}
    current=$prefix$current

    while IFS=$'\t' read -r value detail; do
        if [[ $value == @files ]]; then
            # Ask Readline to handle quotes and escapes for ordinary paths.
            # Use compgen on Bash 3.2 or when a word break split the filename.
            if [[ $prefix == "$detail" ]] && compopt -o default 2>/dev/null; then
                return 0
            fi
            compopt -o filenames 2>/dev/null || :
            path=${current#"$detail"}
            path=${path//\\ / }
            while IFS= read -r value; do
                value=$detail$value
                COMPREPLY+=("${value#"$prefix"}")
            done < <(compgen -f -- "$path")
            return 0
        fi
        COMPREPLY+=("${value#"$prefix"}")
    done < <(command manytop --complete "${args[@]}" "--current=$current" 2>/dev/null)
}

if type compopt >/dev/null 2>&1; then
    complete -F _manytop manytop
else
    complete -o filenames -F _manytop manytop
fi
