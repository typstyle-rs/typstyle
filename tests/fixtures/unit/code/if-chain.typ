#if a < b { true   } else if c < d {  (false,) }   else if 1 + 2 == 3  {  (true, false) }   else  { none }

#if a < b { true   } else if c < d [  false ]   else if 1 + 2 == 3 [*strong*]   else  { none }

#if a < b { true   } else if c < d [
   false ]    else if 1 + 2 == 3 [*strong*]    else  {
    none }

#if a < b {
  true   } else if c < d [  false ]    else if 1 + 2 == 3 [
    *strong*]    else  { none
}

#{ if a < b { true   } else if c < d {  (false,) }   else if 1 + 2 == 3  {  (true, false) }   else  { none }

  if a < b { true   } else if c < d [  false ]   else if 1 + 2 == 3 [*strong*]   else  { none }

         if a < b { true   } else if c < d [
   false ]    else if 1 + 2 == 3 [*strong*]    else  {
    none }

if a < b {
  true   } else if c < d [  false ]    else if 1 + 2 == 3 [
    *strong*]    else  { none
}

}

#if a < b { true; false   } else if c < d [  false ]   else if 1 + 2 == 3 [*strong*]   else  { a = 3; none }

#if a < b { true
 false   } else if c < d [
   false ]   else if 1 + 2 == 3 [*strong*]  else if false { if 0 < 1 { true } }  else  { a = 3
   if 3 > 2 { for i in range(10) { i}   }
   none }

#{
  if func == table.header { "header" }
  else if func == table.footer { "footer" }
  else if func == table.hline {"hline"}
  else if func == table.vline { "vline" }
  else { "cell" }
}

#{ if a {} else if b {} else { } }

#{
  if a { x } /* between */ else { y }
  if a /* condition */ { x } else { y }
  if f(/* nested */ a) { x } else { y }
  if a { x } else /* before block */ { y }
  if a { x } else /* header */ if b { y } else { z }
  if a { x } /* multi
  line */ else { y }
  if a { x } // line
  else { y }
}

#{
  if a { x } else if b {
    y
  } else { z }
  if a {} else if b { x } else {}
  if a [content] else if b { suffix } else { z }
  if { ok } { x } else { y }
  if { ok } { someverylongname } else { y }
  if a { x } else if b /* @typstyle off */ {   y   } else if c { suffix } else { z }
  if somecondition and anothercondition { x }
}

Text #if a { x } else if b { y } else { z } more text.

#if true { "a
   b  " } else { "c" }
