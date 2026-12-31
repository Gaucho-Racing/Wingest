import logo from "../assets/mapache.png";

export function Wordmark() {
  return (
    <div className="wordmark">
      <img src={logo} alt="" />
      <strong>Mapache</strong>
      <span>Wingest</span>
    </div>
  );
}
