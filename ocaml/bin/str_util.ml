(* Small string helpers. *)

let replace_all s sub by =
  let ls = String.length sub and n = String.length s in
  let b = Buffer.create n in
  let rec go i =
    if i > n - ls then Buffer.add_string b (String.sub s i (n - i))
    else if String.sub s i ls = sub then (Buffer.add_string b by; go (i + ls))
    else (Buffer.add_char b s.[i]; go (i + 1))
  in
  if ls = 0 then s else (go 0; Buffer.contents b)

let levenshtein a b =
  let la = String.length a and lb = String.length b in
  let prev = Array.init (lb + 1) Fun.id in
  for i = 1 to la do
    let diag = ref prev.(0) in
    prev.(0) <- i;
    for j = 1 to lb do
      let old = prev.(j) in
      let cost = if a.[i - 1] = b.[j - 1] then 0 else 1 in
      prev.(j) <- min (min (prev.(j) + 1) (prev.(j - 1) + 1)) (!diag + cost);
      diag := old
    done
  done;
  prev.(lb)

(* MESSAGES.md: the closest candidate within distance 2; ties go to the
   first in byte order. *)
let suggest name candidates =
  let best =
    List.fold_left
      (fun best c ->
        let d = levenshtein name c in
        match best with
        | Some (bd, _) when bd <= d -> best
        | _ when d <= 2 -> Some (d, c)
        | _ -> best)
      None (List.sort_uniq compare candidates)
  in
  Option.map snd best
