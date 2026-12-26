//! Calculatrice du menu : + - * / ^ %, parentheses, virgule ou point.
struct Lecteur { t: Vec<char>, i: usize }

/// Rend le resultat si le texte est un vrai calcul (un nombre seul n'en est pas un).
pub fn calculer(s: &str) -> Option<String> {
    let t: Vec<char> = s.chars().filter(|c| !c.is_whitespace()).map(|c| match c { ',' => '.', '×' | 'x' => '*', '÷' => '/', _ => c }).collect();
    if t.len() > 200 || !t.iter().any(|c| c.is_ascii_digit()) || !t.iter().skip(1).any(|c| "+-*/^%".contains(*c)) { return None; }
    let mut l = Lecteur { t, i: 0 };
    let v = l.somme(0)?;
    if l.i != l.t.len() || !v.is_finite() { return None; }
    let v = (v * 1e10).round() / 1e10;
    Some(format!("{v}").replace('.', ","))
}
impl Lecteur {
    fn prend(&mut self, c: char) -> bool {
        let ok = self.t.get(self.i) == Some(&c);
        if ok { self.i += 1; }
        ok
    }
    fn somme(&mut self, n: u32) -> Option<f64> {
        if n > 50 { return None; }
        let mut a = self.produit(n)?;
        loop {
            if self.prend('+') { a += self.produit(n)?; } else if self.prend('-') { a -= self.produit(n)?; } else { return Some(a); }
        }
    }
    fn produit(&mut self, n: u32) -> Option<f64> {
        let mut a = self.signe(n)?;
        loop {
            if self.prend('*') { a *= self.signe(n)?; } else if self.prend('/') { a /= self.signe(n)?; } else if self.prend('%') { a %= self.signe(n)?; } else { return Some(a); }
        }
    }
    fn signe(&mut self, n: u32) -> Option<f64> {
        if n > 50 { return None; }
        if self.prend('-') { return Some(-self.signe(n + 1)?); }
        let a = self.atome(n)?;
        if self.prend('^') { Some(a.powf(self.signe(n + 1)?)) } else { Some(a) }
    }
    fn atome(&mut self, n: u32) -> Option<f64> {
        if self.prend('(') { let v = self.somme(n + 1)?; return self.prend(')').then_some(v); }
        let d = self.i;
        while self.t.get(self.i).is_some_and(|c| c.is_ascii_digit() || *c == '.') { self.i += 1; }
        self.t[d..self.i].iter().collect::<String>().parse().ok()
    }
}
#[cfg(test)]
mod tests {
    use super::calculer;
    #[test]
    fn calculs() {
        for (s, r) in [("2+3*4", "14"), ("(2+3)*4", "20"), ("0,1+0,2", "0,3"), ("-2^2", "-4"), ("2^-1", "0,5"), ("10/4", "2,5")] {
            assert_eq!(calculer(s).as_deref(), Some(r), "{s}");
        }
        for s in ["12", "7-zip", "1/0", "2+", "(1+2", "note"] { assert_eq!(calculer(s), None, "{s}"); }
    }
}
