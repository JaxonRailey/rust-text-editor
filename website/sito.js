// Senza JavaScript le schermate restano tutte visibili, una sotto l'altra.
const giro = document.querySelector(".giro");
const elenco = giro.querySelector('[role="tablist"]');
const schede = [...elenco.querySelectorAll('[role="tab"]')];
const pannelli = schede.map((scheda) => document.getElementById(scheda.getAttribute("aria-controls")));

function scegli(indice) {
    schede.forEach((scheda, i) => {
        scheda.setAttribute("aria-selected", i === indice);
        scheda.tabIndex = i === indice ? 0 : -1;
        pannelli[i].hidden = i !== indice;
    });
}

pannelli.forEach((pannello, i) => {
    pannello.setAttribute("role", "tabpanel");
    pannello.setAttribute("aria-labelledby", schede[i].id);
});
schede.forEach((scheda, i) => scheda.addEventListener("click", () => scegli(i)));
elenco.addEventListener("keydown", (evento) => {
    const attuale = schede.indexOf(document.activeElement);
    const destinazione = {
        ArrowRight: attuale + 1,
        ArrowLeft: attuale - 1,
        Home: 0,
        End: schede.length - 1,
    }[evento.key];
    if (attuale < 0 || destinazione === undefined) return;
    evento.preventDefault();
    const indice = (destinazione + schede.length) % schede.length;
    scegli(indice);
    schede[indice].focus();
});
elenco.hidden = false;
giro.classList.add("con-schede");
scegli(0);

const copia = document.querySelector(".copia");
if (navigator.clipboard) {
    copia.hidden = false;
    copia.addEventListener("click", async () => {
        try {
            await navigator.clipboard.writeText(document.querySelector(".comandi code").textContent);
            copia.textContent = "Copiato";
        } catch {
            copia.textContent = "Non riuscito";
        }
        setTimeout(() => (copia.textContent = "Copia"), 1500);
    });
}
