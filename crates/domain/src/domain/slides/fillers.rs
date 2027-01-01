//! Words that say nothing about what a sprint is for.

/// What is behind an apostrophe is a word of its own, such as the `t` of `don't`.
const ENGLISH: &str = "\
    able about after again almost already also although always another any anybody anyone \
    anything aren because been before being between both but can cannot could couldn d did didn \
    do does doesn doing don done down during each either else enough etc even ever every \
    everybody everyone everything few finally finish finished first get gets getting go goal \
    goals goes going gone got had has hasn have haven having he her here hers him his how \
    however i if instead isn it its itself just later least less let lets like ll m made make \
    makes making many may maybe me might mine more most much must my need needed needs neither \
    never new next no nobody none nor not nothing now off often once one ones only or other \
    others out over own please possible quite rather re really s same shall she should shouldn \
    since so some somebody someone something sometimes soon sprint still stories story such sure \
    t take takes than that theirs them then there these they thing things this those though \
    through till today together too towards under unless until up us use used user users uses \
    using usually ve very via want wanted wants was wasn way we well went were weren what \
    whatever when whenever where whether which while who whole whom whose why will within \
    without won work works would wouldn yes yet you your yours";
const GERMAN: &str = "\
    ab aber alle allem allen aller alles ander andere anderen anderer anderes anstatt auch \
    außerdem bald beide beiden beim benutzer bereits besser bevor bin bis bisher bist bleiben \
    bleibt da dabei dadurch dafür dagegen daher damit danach daneben dann daran darauf daraus \
    darf darin darum darüber dass davon davor dazu dein deine deinen denen denn deren deshalb \
    dessen dich dies diese diesem diesen dieser dieses dir doch dort du durch dürfen ebenso \
    eigene eigenen einfach einige einmal endlich entweder er erst erste ersten es etwa etwas \
    euch euer eure falls fertig ganz gar geben gegen gehen geht gemacht genau gerade gern gibt \
    gleich gut hab habe haben hat hatte hatten hier hin hinter ich ihm ihn ihnen ihr ihre ihrem \
    ihren ihrer immer indem ins irgendwie ist ja je jede jedem jeden jeder jedes jedoch jemand \
    jene jetzt kann kannst kein keine keinem keinen keiner konnte konnten können könnte könnten \
    lassen machen macht man manche mehr mein meine meinen meist mich mir muss musste mussten \
    möchte möchten möglich möglichst müssen nachdem neben nein neu neue neuen neuer neues nicht \
    nichts nie niemand noch nun nur nutzer nächste nächsten ob oben obwohl oder oft ohne schon \
    sehr sein seine seinem seinen seiner seit selbst sich sie sind sobald sodass solange solche \
    soll sollen sollte sollten sondern sonst soweit sowie sowohl statt um uns unser unsere \
    unserem unseren unserer unten unter viel viele vielen vielleicht vor vorher wann war waren \
    warum weder wegen weil weiter welche welchem welchen welcher welches wem wen wenig weniger \
    wenn wer werden wessen wie wieder wir wird wo wobei wodurch wofür wollen wollte womit worden \
    wurde wurden während ziel ziele zudem zusammen zwar zwischen über überall";

/// Whether this word can be in any goal. It is in small letters, and none of those that
/// [`topics`] leaves out.
///
/// [`topics`]: crate::domain::likeness::topics
pub fn is_filler(word: &str) -> bool {
    let words = [ENGLISH, GERMAN].into_iter();
    words
        .flat_map(|words| words.split(' '))
        .any(|filler| filler == word)
}
