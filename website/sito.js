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
